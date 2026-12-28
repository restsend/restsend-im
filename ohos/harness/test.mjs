// End-to-end integration tests: run the ArkTS SDK core (bundled for Node)
// against a real restsend-backend instance.
// Prereq: node build.mjs && backend on :18123
import { test, before } from 'node:test'
import assert from 'node:assert'
import fs from 'node:fs'
import { initHttpAdapter, Api, RestsendClient, SendCallback, ClientOptions, MemoryTable,
  ClientEvents, ClientError, ClientErrorKind } from './sdk.mjs'
import { NodeHttp, NodeWs, NodeMedia } from './adapters.mjs'

const ENDPOINT = process.env.RESTSEND_ENDPOINT ?? 'http://127.0.0.1:18123'
initHttpAdapter(new NodeHttp())

const randomUser = () => 'ark' + Math.random().toString(36).slice(2, 10)

// the backend rate-limits auth, so the whole suite shares 3 logins
const users = {}

function withTimeout(promise, ms, label) {
  return Promise.race([
    promise,
    new Promise((_, reject) => setTimeout(() => reject(new Error('timeout: ' + label)), ms))
  ])
}

function waitFor(pred, ms, label) {
  return withTimeout(new Promise((resolve) => {
    const timer = setInterval(() => {
      if (pred()) {
        clearInterval(timer)
        resolve()
      }
    }, 100)
  }), ms, label)
}

async function withRetry(fn, times = 20, waitMs = 1500) {
  let lastErr
  for (let i = 0; i < times; i++) {
    try {
      return await fn()
    } catch (e) {
      lastErr = e
      const msg = String(e && e.message)
      if (msg.includes('429') || msg.toLowerCase().includes('too many')) {
        await new Promise((r) => setTimeout(r, waitMs))
        continue
      }
      throw e
    }
  }
  throw lastErr
}

before(async () => {
  const emailA = 'ark' + Math.random().toString(36).slice(2, 10)
  const emailB = 'ark' + Math.random().toString(36).slice(2, 10)
  const guestId = 'ark' + Math.random().toString(36).slice(2, 10)
  users.infoA = await withRetry(() => Api.signup(ENDPOINT, emailA, 'pass-123456'))
  users.infoB = await withRetry(() => Api.signup(ENDPOINT, emailB, 'pass-123456'))
  users.infoGuest = await withRetry(() => Api.guestLogin(ENDPOINT, guestId,
    { zaOpenId: 'za-' + guestId, fromSource: 'harness' }))
  users.guestId = guestId
})

test('auth: signup + guest login produce token identities', async () => {
  assert.equal(users.infoA.userId, users.infoA.userId)
  assert.ok(users.infoA.token.length > 0)
  assert.equal(users.infoGuest.userId, users.guestId)
})

test('e2e: connect, send, receive, ack, read sync, typing, history', async (t) => {
  const infoA = users.infoA
  const infoB = users.infoB

  const clientA = new RestsendClient(infoA, () => new NodeWs())
  const clientB = new RestsendClient(infoB, () => new NodeWs())
  const clientA2 = new RestsendClient(infoA, () => new NodeWs()) // A's second device
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
    clientA2.shutdown()
  })

  await Promise.all([clientA.connect(), clientB.connect(), clientA2.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')
  await waitFor(() => clientB.connectionStatus() === 'connected', 10000, 'B connected')

  // A opens a 1:1 chat with B
  const conv = await clientA.api.chatCreate(infoB.userId)
  assert.ok(conv.topicId.length > 0)
  const topicId = conv.topicId

  // B receives the message over ws; A gets an ack with a server seq
  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      resolve({ tid, m })
      const s = { hasRead: false, unreadCountable: true }
      return s
    }
  }), 10000, 'B onTopicMessage')
  const gotAck = withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = (r) => resolve(r)
    clientA.doSendText(topicId, 'hello from arkts', cb)
  }), 10000, 'A ack')
  const { tid, m } = await gotMsg
  // 1:1 topics are aliased per side as "me:peer", so B's topicId differs from A's
  assert.ok(tid.split(':').includes(infoA.userId) && tid.split(':').includes(infoB.userId))
  assert.equal(m.content.text, 'hello from arkts')
  const ack = await gotAck
  assert.ok((ack.seq ?? 0) > 0, 'ack carries a seq')

  // local log became Sent and the conversation healed
  await waitFor(() => {
    const logs = clientA.getLogs(topicId, 10)
    return logs.some((l) => l.id === m.chatId && l.status === 'sent')
  }, 3000, 'A log sent')
  assert.equal(clientA.conversation(topicId).unread, 0)
  assert.ok(clientB.conversation(tid).unread >= 1, 'B unread bumped')

  // B reads -> persisted on the server
  await clientB.setConversationRead(tid, true) // heavy: two-arg rust/android shape
  await waitFor(() => {
    const c = clientB.conversation(tid)
    return c !== undefined && c.lastReadSeq >= (ack.seq ?? 0)
  }, 5000, 'B local read seq')
  const bList = await clientB.api.chatList(50, '', '')
  const bConv = bList.items.find((c) => c.topicId === tid)
  assert.ok(bConv !== undefined && bConv.lastReadSeq >= (ack.seq ?? 0), 'B read state on server')

  // A reads on device 1 -> device 2 (clientA2) receives the read sync
  const gotRead = withTimeout(new Promise((resolve) => {
    clientA2.events.onTopicRead = (tid2, r) => resolve(r)
  }), 10000, 'A2 read sync')
  await clientA.setConversationRead(topicId)
  const read = await gotRead
  assert.ok(read.attendee.startsWith(infoA.userId), 'read sync carries A identity')
  await waitFor(() => {
    const c = clientA2.conversation(topicId)
    return c !== undefined && c.unread === 0
  }, 5000, 'A2 unread cleared')

  // typing
  const gotTyping = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicTyping = (tid2, msg) => resolve(tid2)
  }), 10000, 'B typing')
  clientA.doTyping(topicId)
  assert.equal(await gotTyping, tid)

  // history sync from the server on the fresh device (it already got the
  // live echo, so dedup makes count 0 — assert on merged logs instead)
  const sync = await clientA2.syncChatLogs(topicId, 0)
  assert.ok(sync.lastSeq >= (ack.seq ?? 0), 'sync reports server seq')
  const synced = clientA2.getLogs(topicId, 10)
  assert.ok(synced.some((l) => l.content.text === 'hello from arkts'), 'synced log content')
})

test('recall: peer sees the message marked recalled', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')
  await waitFor(() => clientB.connectionStatus() === 'connected', 10000, 'B connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId
  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      resolve({ tid, m })
      return { hasRead: false, unreadCountable: true }
    }
  }), 10000, 'B message before recall')
  const sent = withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = (r) => resolve(r)
    clientA.doSendText(topicId, 'recall me', cb)
  }), 10000, 'ack before recall')
  const { tid, m } = await gotMsg
  const ack = await sent
  assert.ok(m.chatId !== undefined && m.chatId !== '')

  // A recalls; B's local log flips recall=true
  clientA.doRecall(topicId, m.chatId)
  await waitFor(() => {
    const logs = clientB.getLogs(tid, 10)
    return logs.some((l) => l.id === m.chatId && l.recall)
  }, 10000, 'B sees recall')
  assert.ok((ack.seq ?? 0) > 0)
})

test('remove conversation: local removal with anti-refill', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId
  clientA.doSendText(topicId, 'before remove')
  await waitFor(() => clientA.conversation(topicId) !== undefined, 5000, 'A has conversation')

  await clientA.removeConversation(topicId)
  assert.equal(clientA.conversation(topicId), undefined, 'conversation removed locally')

  // fresh incremental sync must not resurrect it
  await clientA.syncConversations()
  assert.equal(clientA.conversation(topicId), undefined, 'no refill after sync')
})

test('offline queue: messages flush after reconnect', async (t) => {
  let lastWs = null
  const clientA = new RestsendClient(users.infoA, () => {
    lastWs = new NodeWs()
    return lastWs
  })
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')
  await waitFor(() => clientB.connectionStatus() === 'connected', 10000, 'B connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId

  // hard drop, then send while offline: the frame must be queued
  lastWs.kill()
  await waitFor(() => clientA.connectionStatus() === 'broken', 10000, 'A broken')
  clientA.doSendText(topicId, 'offline flush test')

  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      resolve(m)
      return { hasRead: false, unreadCountable: true }
    }
  }), 20000, 'B receives flushed message')
  await waitFor(() => clientA.connectionStatus() === 'connected', 15000, 'A reconnected')
  const m = await gotMsg
  assert.equal(m.content.text, 'offline flush test')
})

test('kickout: force-offline frame shuts the client down', async (t) => {  const opts = new ClientOptions()
  opts.nonce = 'kk99'
  const client = new RestsendClient(users.infoGuest, () => new NodeWs(), undefined, opts)
  t.after(() => client.shutdown())
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 10000, 'connected')

  const kicked = withTimeout(new Promise((resolve) => {
    client.events.onKickoff = (reason) => resolve(reason)
  }), 10000, 'kick frame')
  const http = new NodeHttp()
  const resp = await http.request('POST', `${ENDPOINT}/api/kick/harmony:kk99`,
    { 'Authorization': `Bearer ${users.infoGuest.token}` }, '')
  assert.equal(resp.status, 200)
  await kicked
  await waitFor(() => client.connectionStatus() === 'shutdowned', 5000, 'shutdowned')
})

test('heartbeat: connection stays healthy on a short ping interval', async (t) => {
  const opts = new ClientOptions()
  opts.pingIntervalSecs = 2
  const client = new RestsendClient(users.infoGuest, () => new NodeWs(), undefined, opts)
  t.after(() => client.shutdown())
  let pingFailed = false
  client.events.onPingFailed = () => {
    pingFailed = true
  }
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 10000, 'connected')
  // ~3 ping cycles must pass without failures or drops
  await new Promise((r) => setTimeout(r, 6500))
  assert.equal(pingFailed, false, 'no ping failures')
  assert.equal(client.connectionStatus(), 'connected')
})

// A fake peer inside a socket that never drops: it answers keepalive pings
// only while `respond` is true, i.e. a "half-dead" link when respond=false.
class ProbeWs {
  constructor(state) {
    this.state = state
    this.sent = []
    this.events = null
    this.closed = false
    state.instances.push(this)
  }

  connect(url, headers, events) {
    this.events = events
    setTimeout(() => {
      if (!this.closed) {
        events.onOpen()
      }
    }, 0)
    return Promise.resolve(101)
  }

  send(text) {
    this.sent.push(text)
    try {
      const frame = JSON.parse(text)
      if (frame.type === 'ping' && this.state.respond) {
        const chatId = frame.chatId
        const content = frame.content
        const events = this.events
        const self = this
        setTimeout(() => {
          if (!self.closed && events) {
            events.onMessage(JSON.stringify({ type: 'resp', chatId, code: 200, content }))
          }
        }, this.state.pongDelayMs)
      }
    } catch {}
  }

  close() {
    this.closed = true
    const events = this.events
    if (events) {
      setTimeout(() => events.onClose('closed'), 0)
    }
  }

  pings() {
    return this.sent.filter((t) => {
      try {
        return JSON.parse(t).type === 'ping'
      } catch {
        return false
      }
    }).length
  }
}

test('keepalive: silent link is judged dead once, then reconnected', async (t) => {
  const state = { respond: false, pongDelayMs: 0, instances: [] }
  const opts = new ClientOptions()
  opts.pingIntervalSecs = 1
  opts.pingTimeoutSecs = 1
  const client = new RestsendClient(users.infoGuest, () => new ProbeWs(state), undefined, opts)
  t.after(() => client.shutdown())
  const failures = []
  let connects = 0
  client.events.onPingFailed = (reason) => failures.push({ reason, at: Date.now() })
  client.events.onConnected = () => {
    connects += 1
  }
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 5000, 'connected')

  // half-dead link (socket open, pongs never come): must be detected and the
  // client must reconnect on its own
  await waitFor(() => failures.length >= 1, 8000, 'death reported once')
  await waitFor(() => connects >= 2, 8000, 'reconnected after death')

  // a fresh connection starts with a clean probe state (no stale cross-
  // connection ping chatId / sentAt / miss counter)
  const conn = client['conn']
  assert.equal(conn['pingChatId'], '', 'pending ping cleared across reconnect')
  assert.equal(conn['pingSentAt'], 0, 'pingSentAt cleared across reconnect')
  assert.equal(conn['pingMisses'], 0, 'miss counter cleared across reconnect')

  // failures are one-shot per death, never repeated every second by the sweeper
  await new Promise((r) => setTimeout(r, 3500))
  for (let i = 1; i < failures.length; i++) {
    const gap = failures[i].at - failures[i - 1].at
    assert.ok(gap >= 1500, `onPingFailed must not repeat every second (gap ${gap}ms)`)
  }
  assert.ok(failures.length <= 4, `no failure spam: ${JSON.stringify(failures)}`)
  assert.ok(failures.every((f) => f.reason === 'ping timeout'),
    `failure reasons sane: ${JSON.stringify(failures)}`)

  // when the peer starts answering again the client settles and stays healthy.
  // One in-flight probe sent before the flip may still complete a death
  // decision, so let the current cycle settle before asserting stability.
  state.respond = true
  await new Promise((r) => setTimeout(r, 6000))
  const mark = failures.length
  const markConnects = connects
  await new Promise((r) => setTimeout(r, 5000))
  assert.equal(failures.length, mark, 'no failures after the peer recovers')
  assert.equal(connects, markConnects, 'no further reconnects after recovery')
  assert.equal(client.connectionStatus(), 'connected')
})

test('keepalive: late pong within tolerance does not kill the link', async (t) => {
  // pongs come ~1.2s late while the per-probe timeout is 1s: the first probe
  // "misses" but the run of misses never reaches 2 (rust parity). Note the
  // late RTT may also surface the documented clock-diff report — that is not
  // a death; only 'ping timeout' verdicts and reconnects are forbidden here.
  const state = { respond: true, pongDelayMs: 1200, instances: [] }
  const opts = new ClientOptions()
  opts.pingIntervalSecs = 2
  opts.pingTimeoutSecs = 1
  const client = new RestsendClient(users.infoGuest, () => new ProbeWs(state), undefined, opts)
  t.after(() => client.shutdown())
  const failures = []
  let connects = 0
  client.events.onPingFailed = (reason) => failures.push(reason)
  client.events.onConnected = () => {
    connects += 1
  }
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 5000, 'connected')
  await new Promise((r) => setTimeout(r, 7000))
  const deaths = failures.filter((r) => r === 'ping timeout')
  assert.equal(deaths.length, 0, `slow-but-alive peer must not be failed (${failures})`)
  assert.ok(failures.every((r) => r.startsWith('clock diff')),
    `only clock-diff reports allowed: ${JSON.stringify(failures)}`)
  assert.equal(connects, 1, 'no reconnect on a slow-but-alive peer')
  assert.equal(client.connectionStatus(), 'connected')
})

test('keepalive: appActive probes a connected-but-silent link', async (t) => {
  const state = { respond: true, pongDelayMs: 0, instances: [] }
  const opts = new ClientOptions()
  opts.pingIntervalSecs = 30 // interval ticks never race this test
  const client = new RestsendClient(users.infoGuest, () => new ProbeWs(state), undefined, opts)
  t.after(() => client.shutdown())
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 5000, 'connected')

  const conn = client['conn']
  const ws = state.instances[state.instances.length - 1]

  // fresh link: appActive must not probe redundantly
  const before2 = ws.pings()
  conn.lastAliveAt = Date.now()
  client.appActive()
  await new Promise((r) => setTimeout(r, 500))
  assert.equal(ws.pings(), before2, 'no redundant probe on a fresh link')

  // resume-like: nothing heard for over a keepalive interval -> probe at once
  const before = ws.pings()
  conn.lastAliveAt = Date.now() - 31000
  client.appActive()
  await waitFor(() => ws.pings() > before, 2000, 'proactive probe sent')
  await waitFor(() => conn['pingChatId'] === '', 2000, 'probe settled by pong')
  assert.equal(client.connectionStatus(), 'connected')
})

test('keepalive: pong fully resets pending probe state', async (t) => {
  const state = { respond: true, pongDelayMs: 200, instances: [] }
  const opts = new ClientOptions()
  opts.pingIntervalSecs = 30
  const client = new RestsendClient(users.infoGuest, () => new ProbeWs(state), undefined, opts)
  t.after(() => client.shutdown())
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 5000, 'connected')

  const conn = client['conn']
  conn.lastAliveAt = Date.now() - 60000
  client.appActive() // force a probe now
  await waitFor(() => conn['pingChatId'] !== '', 2000, 'probe pending')
  await waitFor(() => conn['pingChatId'] === '', 2000, 'pong settled the probe')
  assert.equal(conn['pingSentAt'], 0, 'pingSentAt fully reset on pong')
  assert.equal(conn['pingMisses'], 0, 'miss counter fully reset on pong')
  assert.deepEqual(conn['stalePingIds'], [], 'stale probe ids cleared on pong')
  assert.equal(conn.pingTimeout(), false, 'no overdue state after pong')
  assert.equal(client.connectionStatus(), 'connected')
})

test('reconnect: killed connection is restored automatically', async (t) => {
  const info = users.infoGuest
  let lastWs = null
  const client = new RestsendClient(info, () => {
    lastWs = new NodeWs()
    return lastWs
  })
  t.after(() => client.shutdown())

  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 10000, 'first connect')

  // hard-drop the underlying socket; the loop must reconnect with backoff
  lastWs.kill()
  await waitFor(() => client.connectionStatus() === 'connected', 15000, 'reconnected')
  assert.equal(client.connectionStatus(), 'connected')
})

test('persistence: conversations and logs survive a restart via local store', async (t) => {
  const store = new MemoryTable()
  const factory = () => new NodeWs()
  const clientA = new RestsendClient(users.infoA, factory, store)
  t.after(() => clientA.shutdown())
  await clientA.connect()
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topicId, 'persisted message', cb)
  }), 10000, 'ack')
  await waitFor(() => clientA.conversation(topicId) !== undefined, 5000, 'conversation merged')
  clientA.shutdown()

  // a brand new client over the SAME store must see data offline (hydrate only)
  const clientA2 = new RestsendClient(users.infoA, factory, store)
  t.after(() => clientA2.shutdown())
  await clientA2.hydrate()
  assert.ok(clientA2.conversation(topicId) !== undefined, 'conversation hydrated')
  assert.ok(clientA2.getLogs(topicId, 10).some((l) => l.content.text === 'persisted message'),
    'log hydrated')
})

test('media: image upload, delivery with attachment url, download round-trip', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs(), undefined, undefined, new NodeMedia())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs(), undefined, undefined, new NodeMedia())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId

  const bytes = Buffer.from([0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4, 5, 6, 7, 8])
  const filePath = '/tmp/opencode/arkts-e2e-upload.bin'
  fs.mkdirSync('/tmp/opencode', { recursive: true })
  fs.writeFileSync(filePath, bytes)

  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      resolve(m)
      return { hasRead: false, unreadCountable: true }
    }
  }), 15000, 'B image message')
  const chatId = clientA.doSendImage(topicId, filePath, 'e2e-image.png')
  assert.ok(chatId.length === 10)

  const m = await gotMsg
  assert.equal(m.content.type, 'image')
  const att = m.content.attachment
  assert.ok(att !== undefined && att.url !== '', 'attachment url present')
  assert.equal(att.status, 'done', 'attachment status parsed')
  assert.ok('filePath' in att && 'urlOrData' in att, 'attachment has filePath/urlOrData fields')

  const localImage = clientA.getLogs(topicId, 10).find((l) => l.id === chatId)
  assert.equal(localImage.content.attachment.filePath, filePath, 'local attachment keeps filePath')

  // download through the sdk and compare bytes
  const savePath = '/tmp/opencode/arkts-e2e-download.bin'
  await clientB.downloadAttachment(att.url, savePath)
  const downloaded = fs.readFileSync(savePath)
  assert.ok(Buffer.compare(bytes, downloaded) === 0, 'downloaded bytes identical')

  // local sender log became sent
  await waitFor(() => {
    const logs = clientA.getLogs(topicId, 10)
    return logs.some((l) => l.id === chatId && l.status === 'sent')
  }, 8000, 'A image log sent')
})

test('group: create topic, both members receive, members and quit', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientB.connectionStatus() === 'connected', 10000, 'B connected')

  const topic = await clientA.createTopic('e2e-group', [users.infoB.userId, users.infoGuest.userId])
  assert.ok(topic.id.length > 0)
  assert.equal(topic.name, 'e2e-group')

  // group topics are real ids: both sides see the same topicId
  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      resolve({ tid, m })
      return { hasRead: false, unreadCountable: true }
    }
  }), 10000, 'B group message')
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topic.id, 'hello group', cb)
  }), 10000, 'group ack')
  const { tid, m } = await gotMsg
  assert.equal(tid, topic.id, 'group topicId identical on both sides')
  assert.equal(m.content.text, 'hello group')

  const members = await clientA.topicMembers(topic.id)
  const ids = members.items.map((u) => u.userId)
  assert.ok(ids.includes(users.infoA.userId) && ids.includes(users.infoB.userId), 'both members listed')
  const memberIds = await clientA.getTopicMemberIds(topic.id)
  assert.ok(memberIds.includes(users.infoB.userId), 'member ids helper works')

  await clientB.quitTopic(topic.id)
  const after = await clientA.topicMembers(topic.id)
  assert.ok(!after.items.map((u) => u.userId).includes(users.infoB.userId), 'B removed after quit')
  assert.ok(after.items.map((u) => u.userId).includes(users.infoGuest.userId), 'others stay')
})

test('gap fill: missed messages are pulled automatically on next live frame', async (t) => {
  let bWs = null
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => {
    bWs = new NodeWs()
    return bWs
  })
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')
  await waitFor(() => clientB.connectionStatus() === 'connected', 10000, 'B connected')

  const conv = await clientA.api.chatCreate(users.infoB.userId)
  const topicId = conv.topicId
  let bTopic = ''
  const seen = []
  clientB.events.onTopicMessage = (tid, m) => {
    bTopic = tid
    seen.push(m.content.text)
    return { hasRead: false, unreadCountable: true }
  }
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topicId, 'gap-msg-1', cb)
  }), 10000, 'msg1 ack')
  await waitFor(() => seen.includes('gap-msg-1'), 5000, 'B got msg1')

  // B goes offline; A sends two messages that B will miss live
  bWs.kill()
  await waitFor(() => clientB.connectionStatus() === 'broken', 10000, 'B broken')
  await clientA.sendViaHttp(topicId, 'gap-msg-2')
  await clientA.sendViaHttp(topicId, 'gap-msg-3')
  await waitFor(() => clientB.connectionStatus() === 'connected', 15000, 'B reconnected')

  // next live frame opens a seq gap -> sdk pulls 2 and 3 automatically
  // (synced logs fire onLogsChanged, not onTopicMessage — assert on logs,
  // keyed by B's own topic alias)
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topicId, 'gap-msg-4', cb)
  }), 10000, 'msg4 ack')
  await waitFor(() => {
    const logs = clientB.getLogs(bTopic, 20)
    return logs.some((l) => l.content.text === 'gap-msg-2') &&
      logs.some((l) => l.content.text === 'gap-msg-3')
  }, 10000, 'gap filled')
  assert.ok(seen.includes('gap-msg-4'))
})

test('settings + http fallback + extra frame', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  t.after(() => clientA.shutdown())
  await clientA.connect()
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'connected')

  const conv = await clientA.createChat(users.infoB.userId)
  const topicId = conv.topicId

  await clientA.setConversationMute(topicId, true)
  assert.equal(clientA.conversation(topicId).mute, true, 'mute applied locally')
  await clientA.setConversationSticky(topicId, true)
  assert.equal(clientA.conversation(topicId).sticky, true, 'sticky applied locally')
  await clientA.setConversationRemark(topicId, 'my friend')
  assert.equal(clientA.conversation(topicId).remark, 'my friend', 'remark applied locally')

  // http fallback send works without relying on the ws
  const seq = await clientA.sendViaHttp(topicId, 'via http fallback')
  assert.ok(seq > 0, 'http send returns seq')

  // update extra of the last log via ws frame (rust doUpdateExtra)
  const last = clientA.getLogs(topicId, 1)[0]
  assert.ok(last !== undefined, 'log exists for extra update')
  const chatId = clientA.doUpdateExtra(topicId, last.id, { "pinned-note": "hello extra" })
  assert.ok(chatId.length === 10)
})

test('parity: error kinds, getUser cache, countable, mentions, ping ack', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')

  // error mapping: bad token -> TokenExpired kind
  const bad = new RestsendClient({ ...users.infoA, token: 'invalid-token' }, () => new NodeWs())
  let expired = false
  bad.events.onTokenExpired = () => { expired = true }
  t.after(() => bad.shutdown())
  bad.connect().catch(() => {})
  await waitFor(() => expired, 10000, 'token expired event')

  // getUser via server + cache
  const u = await clientA.getUser(users.infoB.userId)
  assert.ok(u !== undefined && u.userId === users.infoB.userId)
  const cached = await clientA.getUser(users.infoB.userId, false)
  assert.equal(cached.userId, users.infoB.userId)

  // host-customizable countable: never bump unread
  let countCalls = 0
  clientB.setCountableCallback((content) => {
    countCalls += 1
    return false
  })
  const conv = await clientA.createChat(users.infoB.userId)
  const topicId = conv.topicId
  let cbTopic = ''
  const gotMsg = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => {
      cbTopic = tid
      resolve(m)
      return { hasRead: false, unreadCountable: true }
    }
  }), 10000, 'B countable message')
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topicId, 'countable check', cb)
  }), 10000, 'ack countable')
  await gotMsg
  assert.ok(countCalls >= 1, 'countable callback invoked for the frame')
  assert.ok(cbTopic.split(':').includes(users.infoB.userId), 'B alias topic key')

  // mentions + reply reach the peer
  const gotRich = withTimeout(new Promise((resolve) => {
    clientB.events.onTopicMessage = (tid, m) => resolve(m)
  }), 10000, 'B rich message')
  const replyTarget = clientA.getLogs(topicId, 5).find((l) => (l.seq ?? 0) > 0)
  clientA.doSendText(topicId, 'hey @bob', undefined, { mentions: [users.infoB.userId], replyId: replyTarget?.id })
  const rich = await gotRich
  assert.ok((rich.content.mentions ?? []).includes(users.infoB.userId), 'mentions delivered')
  assert.equal(rich.content.reply, replyTarget?.id, 'reply id delivered')

  // manual ping gets an ack
  const pingAcked = withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve(true)
    clientA.doPing(cb)
  }), 10000, 'ping ack')
  assert.ok(await pingAcked)

  // mark unread bumps locally (server flags the conversation unread too)
  await clientB.setConversationRead(cbTopic)
  await clientB.markConversationUnread(cbTopic)
  assert.ok((clientB.conversation(cbTopic)?.unread ?? 0) >= 1, 'unread bumped locally')

  // saveChatLogs + searchChatLog
  clientA.saveChatLogs([{
    topicId: topicId, id: 'saved-1', seq: 99999, createdAt: '', senderId: 'someone',
    content: { type: 'text', text: 'the needle in haystack' }, read: false,
    recall: false, status: 'received', cachedAt: Date.now()
  }])
  const hits = clientA.searchChatLog(topicId, undefined, 'needle')
  assert.ok(hits.items.length === 1 && hits.items[0].id === 'saved-1', 'search finds saved log')
})

test('parity2: topic admin surface, downloadFile, keepalive, filters', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'A connected')

  // group with rust-named methods
  const topic = await clientA.createTopic('parity-group', [users.infoB.userId, users.infoGuest.userId])
  const got = await clientA.getTopic(topic.id)
  assert.equal(got.id, topic.id)

  const admins = await clientA.getTopicAdmins(topic.id)
  assert.ok(Array.isArray(admins), 'admins list fetched')

  const owner = await clientA.getTopicOwner(topic.id)
  assert.equal(owner?.userId, users.infoA.userId, 'owner resolved')

  // admin ops via rust-named facade
  await clientA.addTopicAdmin(topic.id, users.infoB.userId)
  const admins2 = await clientA.getTopicAdmins(topic.id)
  assert.ok(admins2.some((u) => u.userId === users.infoB.userId), 'B became admin')
  await clientA.removeTopicAdmin(topic.id, users.infoB.userId)

  await clientA.silentTopicMember(topic.id, users.infoGuest.userId, '60')
  await clientA.addTopicMember(topic.id, users.infoGuest.userId)

  await clientA.updateTopic(topic.id, 'renamed-group', '')
  assert.equal((await clientA.getTopic(topic.id)).name, 'renamed-group')

  // notice update must not throw (server echo of notice is not guaranteed)
  await clientA.updateTopicNotice(topic.id, 'notice text')

  // give the group activity so a conversation exists for A
  await withTimeout(new Promise((resolve) => {
    const cb = new SendCallback()
    cb.onAck = () => resolve()
    clientA.doSendText(topic.id, 'group hello', cb)
  }), 10000, 'group ack')
  await clientA.syncConversations()

  // filters (wasm parity) — topic must be merged locally first
  const filtered = clientA.filterConversation((c) => c.topicId === topic.id)
  assert.ok(filtered.length >= 1, 'filterConversation works')
  const firstPage = await clientA.syncFirstPageConversations()
  assert.ok(Array.isArray(firstPage))

  // runtime keepalive change
  clientA.setKeepaliveIntervalSecs(45)

  // downloadFile with callback (round-trip through a real uploaded attachment)
  const bytes = Buffer.from([1, 2, 3, 4, 5, 6, 7, 8, 9])
  fs.writeFileSync('/tmp/opencode/arkts-dl-src.bin', bytes)
  const clientMedia = new RestsendClient(users.infoA, () => new NodeWs(), undefined, undefined, new NodeMedia())
  t.after(() => clientMedia.shutdown())
  const up = await clientMedia.attachments.upload('/tmp/opencode/arkts-dl-src.bin', 'parity-dl.bin')
  const savePath = await clientMedia.downloadFile(up.path)
  assert.ok(fs.readFileSync(savePath).equals(bytes), 'downloadFile round-trip')
})

test('parity3: cancel semantics, keepalive runtime, knock flow', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  const clientB = new RestsendClient(users.infoB, () => new NodeWs())
  t.after(() => {
    clientA.shutdown()
    clientB.shutdown()
  })
  await Promise.all([clientA.connect(), clientB.connect()])
  const conv = await clientA.createChat(users.infoB.userId)
  const topicId = conv.topicId

  // cancelSend keeps the log but marks it failed (rust parity)
  const chatId = clientA.doSendText(topicId, 'will be cancelled')
  clientA.cancelSend(chatId)
  const log = clientA.getChatLog(topicId, chatId)
  assert.ok(log !== undefined, 'log kept after cancel')
  assert.equal(log.status, 'sendFailed', 'log marked sendFailed')

  // knock -> accept flow (C joins A's group via request)
  const infoC = await withRetry(() => Api.signup(ENDPOINT, randomUser(), 'pass-123456'))
  const topic = await clientA.createTopic('knock-group',
    [users.infoGuest.userId, users.infoB.userId], '', { multiple: true, knockNeedVerify: true })
  const clientC = new RestsendClient(infoC, () => new NodeWs())
  t.after(() => clientC.shutdown())
  await clientC.connect()
  await clientC.joinTopic(topic.id, 'let me in')
  const knocks = await clientA.getTopicKnocks(topic.id)
  assert.ok(knocks.some((k) => k.userId === infoC.userId), 'knock listed')
  await clientA.acceptTopicJoin(topic.id, infoC.userId, 'welcome')
  const members = await clientA.topicMembers(topic.id)
  assert.ok(members.items.map((u) => u.userId).includes(infoC.userId), 'C joined after accept')
})

test('callbacks: rust/android naming aliases', () => {
  const ev = new ClientEvents()
  let broken = ''
  let kick = ''
  let seen = null
  ev.onNetBroken = (r) => { broken = r }
  ev.onKickoffByOtherClient = (r) => { kick = r }
  ev.onNewMessage = (tid, m) => {
    seen = m
    return { hasRead: true, unreadCountable: false }
  }
  ev.onBroken('net')
  ev.onKickoff('other')
  const st = ev.onTopicMessage('t1', { type: 'chat' })
  assert.equal(broken, 'net', 'onNetBroken alias')
  assert.equal(kick, 'other', 'onKickoffByOtherClient alias')
  assert.ok(seen !== null && seen.type === 'chat', 'onNewMessage alias')
  assert.deepEqual(st, { hasRead: true, unreadCountable: false })
})

class FakeWs {
  constructor() {
    this.sent = []
    this.events = null
    this.closed = false
  }

  connect(url, headers, events) {
    this.events = events
    setTimeout(() => {
      if (!this.closed) {
        events.onOpen()
      }
    }, 0)
    return Promise.resolve(101)
  }

  send(text) {
    this.sent.push(text)
  }

  close() {
    this.closed = true
    const events = this.events
    if (events) {
      setTimeout(() => events.onClose('closed'), 0)
    }
  }

  emit(frame) {
    if (this.events) {
      this.events.onMessage(JSON.stringify(frame))
    }
  }

  fail(reason) {
    if (this.events) {
      this.events.onError(reason)
    }
  }
}

test('connect: resolves without syncing and exposes connection errors', async () => {
  const ws = new FakeWs()
  const info = { ...users.infoA, endpoint: 'http://127.0.0.1:1' }
  const client = new RestsendClient(info, () => ws)
  // must resolve even though the HTTP endpoint is unreachable: connect() does
  // not await syncConversations anymore
  await withTimeout(client.connect(), 3000, 'connect resolves')
  await waitFor(() => client.connectionStatus() === 'connected', 3000, 'fake ws connected')

  ws.fail('boom')
  const errors = client.getAndClearErrors()
  assert.ok(errors.some((e) => e.includes('boom')), 'error log drained')
  assert.equal(client.getAndClearErrors().length, 0, 'error log cleared')
  assert.equal(client.getPingTimeoutSecs(), 5)
  client.shutdown()
})

test('system/unknown handlers can return a response frame', async () => {
  const ws = new FakeWs()
  const client = new RestsendClient(users.infoA, () => ws)
  await client.connect()
  await waitFor(() => client.connectionStatus() === 'connected', 3000, 'fake ws connected')

  client.events.onSystemRequest = (m) =>
    ({ type: 'resp', chatId: m.chatId, topicId: m.topicId, code: 200 })
  ws.emit({ type: 'system', chatId: 'sys-1', message: 'hello' })
  assert.ok(ws.sent.some((text) => {
    const frame = JSON.parse(text)
    return frame.type === 'resp' && frame.chatId === 'sys-1'
  }), 'system response sent back')

  let unknownCalled = false
  client.events.onUnknownRequest = () => {
    unknownCalled = true
    return undefined
  }
  const before = ws.sent.length
  ws.emit({ type: 'weird-frame', chatId: 'u-1' })
  assert.ok(unknownCalled, 'unknown handler called')
  assert.equal(ws.sent.length, before, 'no response when handler returns undefined')
  client.shutdown()
})

test('guest login forwards the extra map', async () => {
  const captured = []
  initHttpAdapter({
    request: async (method, url, headers, body) => {
      captured.push({ method, url, body })
      return {
        status: 200,
        body: JSON.stringify({
          email: 'guest-x', displayName: 'guest-x', token: 't',
          profile: { avatar: '' }, isStaff: false
        })
      }
    }
  })
  try {
    await Api.guestLogin(ENDPOINT, 'guest-x', { zaOpenId: 'z-1', fromSource: 'harness' })
  } finally {
    initHttpAdapter(new NodeHttp())
  }
  assert.equal(captured.length, 1)
  const body = JSON.parse(captured[0].body)
  assert.equal(body.extra.zaOpenId, 'z-1')
  assert.equal(body.extra.fromSource, 'harness')
})

test('api: relative avatars and icons are made absolute', async () => {
  const api = new Api(ENDPOINT, users.infoB.token)
  const profile = await api.getProfile(users.infoB.userId)
  assert.ok(profile.avatar === '' || profile.avatar.startsWith(ENDPOINT),
    'avatar resolved against endpoint: ' + profile.avatar)
})

test('sync: conversations are paged and every page is merged', async () => {
  const owner = new RestsendClient(users.infoA, () => new NodeWs())
  const peer = new RestsendClient(users.infoB, () => new NodeWs())
  const topicIds = []
  for (let i = 0; i < 3; i++) {
    const topic = await owner.createTopic('page-' + Date.now() + '-' + i,
      [users.infoB.userId, users.infoGuest.userId])
    topicIds.push(topic.id)
    await owner.sendViaHttp(topic.id, 'page message ' + i)
  }
  const r = await peer.syncConversations(1)
  assert.ok(r.count >= 3, 'multiple pages merged: ' + r.count)
  for (const id of topicIds) {
    assert.ok(peer.conversation(id) !== undefined, 'conversation merged: ' + id)
  }
})

test('sync: server-side removal arrives through the removed list', async () => {
  const owner = new RestsendClient(users.infoA, () => new NodeWs())
  const device = new RestsendClient(users.infoA, () => new NodeWs())
  const topic = await owner.createTopic('removed-' + Date.now(),
    [users.infoB.userId, users.infoGuest.userId])
  await owner.sendViaHttp(topic.id, 'before removal')

  await device.syncConversations(50)
  assert.ok(device.conversation(topic.id) !== undefined, 'device sees conversation')

  await owner.api.chatRemove(topic.id)
  const r = await device.syncConversations(50)
  assert.equal(device.conversation(topic.id), undefined, 'removed list applied')
  assert.ok(typeof r.lastRemovedAt === 'string', 'removed cursor reported')
})

test('sync: syncLogs pulls message history for synced conversations', async () => {
  const owner = new RestsendClient(users.infoA, () => new NodeWs())
  const device = new RestsendClient(users.infoA, () => new NodeWs())
  const topic = await owner.createTopic('logs-' + Date.now(),
    [users.infoB.userId, users.infoGuest.userId])
  await owner.sendViaHttp(topic.id, 'history message')

  const r = await device.syncConversations(50, { syncLogs: true, syncLogsMaxCount: 50 })
  assert.ok(r.count >= 1)
  const logs = device.getLogs(topic.id, 20)
  assert.ok(logs.some((l) => l.content.text === 'history message'), 'chat logs synced')
})

test('robustness: malformed frames do not crash the client', async (t) => {
  const clientA = new RestsendClient(users.infoA, () => new NodeWs())
  t.after(() => clientA.shutdown())
  await clientA.connect()
  await waitFor(() => clientA.connectionStatus() === 'connected', 10000, 'connected')

  // feed the parser garbage directly: must not throw out of handleFrame
  const garbage = [
    'not json at all',
    '{"type":123}',
    '{"type":"chat"}',
    '{"type":"chat","topicId":"x","content":{"type":"text","text":123}}',
    '{"type":"resp","chatId":null,"code":"abc"}',
    ''
  ]
  for (const g of garbage) {
    try {
      clientA['handleFrame'](g)
    } catch (e) {
      assert.fail(`handleFrame threw on ${JSON.stringify(g)}: ${e}`)
    }
  }
  assert.equal(clientA.connectionStatus(), 'connected', 'still connected after garbage')
})

test('rate limit: 429 on /chat/list is retried with backoff and reported via onRateLimited', async (t) => {
  const calls = []
  globalThis.__restsendHttpHook = async (method, url) => {
    if (!url.endsWith('/api/chat/list')) {
      return undefined
    }
    calls.push(url)
    if (calls.length <= 2) {
      // restsend backend shape: Retry-After header + retryAfterMs body hint
      return {
        status: 429,
        body: JSON.stringify({ error: 'too many requests', code: 429, retryAfterMs: 1000 }),
        headers: { 'content-type': 'application/json', 'retry-after': '1' }
      }
    }
    return {
      status: 200,
      body: JSON.stringify({
        total: 1, hasMore: false, offset: 1,
        items: [{ ownerId: users.infoA.userId, topicId: 'rl-topic', updatedAt: '2026-01-01T00:00:00Z' }],
        removed: []
      }),
      headers: { 'content-type': 'application/json' }
    }
  }
  t.after(() => { delete globalThis.__restsendHttpHook })

  const opts = new ClientOptions()
  opts.rateLimitMaxBackoffMs = 100 // the advised 1000ms is capped so the test stays fast
  const client = new RestsendClient(users.infoA, () => new NodeWs(), undefined, opts)
  const rateLimited = []
  client.events.onRateLimited = (ms, attempt) => { rateLimited.push([ms, attempt]) }

  const r = await withTimeout(client.syncConversations(50), 10000, 'sync after 429')
  assert.equal(r.count, 1)
  assert.equal(calls.length, 3, '2 rejected + 1 accepted')
  assert.deepEqual(rateLimited.map(([, attempt]) => attempt), [1, 2])
  assert.ok(rateLimited.every(([ms]) => ms === 100), 'advised wait honoured (capped): ' + JSON.stringify(rateLimited))
  assert.ok(client.conversation('rl-topic') !== undefined, 'page after the retries was merged')
})

test('rate limit: gives up after maxRateLimitRetries with a RateLimited error', async (t) => {
  let calls = 0
  globalThis.__restsendHttpHook = async (method, url) => {
    if (!url.endsWith('/api/chat/list')) {
      return undefined
    }
    calls += 1
    // proxy style 429: no JSON, no Retry-After -> caller-side backoff
    return { status: 429, body: '<html>429 Too Many Requests</html>', headers: {} }
  }
  t.after(() => { delete globalThis.__restsendHttpHook })

  const opts = new ClientOptions()
  opts.maxRateLimitRetries = 1
  opts.rateLimitBaseBackoffMs = 10
  opts.rateLimitMaxBackoffMs = 100
  const client = new RestsendClient(users.infoA, () => new NodeWs(), undefined, opts)
  const waits = []
  client.events.onRateLimited = (ms, attempt) => { waits.push([ms, attempt]) }

  await assert.rejects(() => client.syncConversations(50),
    (e) => e instanceof ClientError && e.kind === ClientErrorKind.RateLimited && e.status === 429)
  assert.equal(calls, 2, 'first attempt + 1 retry')
  assert.deepEqual(waits, [[100, 1]])

  // giving up leaves a cool-down behind: longer than rateLimitMaxBackoffMs -> fail fast, no request
  client.opts.rateLimitMaxBackoffMs = 1
  const before = calls
  await assert.rejects(() => client.syncConversations(50),
    (e) => e.kind === ClientErrorKind.RateLimited && e.retryAfterMs > 0)
  assert.equal(calls, before, 'no request while the cool-down is longer than the max backoff')
})
