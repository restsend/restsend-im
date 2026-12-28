import { describe, it, expect, afterEach } from 'vitest'
const { Client } = await import('../pkg/restsend_wasm.js')

const endpoint = 'http://127.0.0.1:9190'
const realFetch = window.fetch
let calls = []

/**
 * Build a canned response for `url`. reqwest-wasm parses `Response.url` after
 * fetch, and a script-built Response has an empty read-only url, so it is
 * pinned on the instance.
 */
function reply(url, body, init) {
    const resp = new Response(body, init)
    Object.defineProperty(resp, 'url', { value: url })
    return resp
}

/**
 * Intercept `/api/chat/list`: answer 429 for the first `rejectFirst` calls
 * (with the restsend backend headers + body), then a single conversation.
 */
function stubChatList(rejectFirst, status = 429) {
    calls = []
    window.fetch = async (input, init) => {
        const url = typeof input === 'string' ? input : input.url
        if (!url.endsWith('/api/chat/list')) {
            return realFetch(input, init)
        }
        calls.push(url)
        const headers = { 'Content-Type': 'application/json' }
        if (calls.length <= rejectFirst) {
            if (status === 429) {
                headers['Retry-After'] = '1'
            }
            return reply(url, JSON.stringify({ error: status === 429 ? 'too many requests' : 'internal server error', code: status, retryAfterMs: 1000 }), { status, headers })
        }
        return reply(url, JSON.stringify({
            total: 1, hasMore: false, offset: 1,
            items: [{ ownerId: 'vitalik', topicId: 'rl-topic', attendee: 'alice', updatedAt: '2026-01-01T00:00:00Z' }],
            removed: []
        }), { status: 200, headers })
    }
}

function sync(client) {
    return new Promise((resolve) => {
        client.syncConversations({
            onsuccess(updatedAt, count) { resolve({ ok: true, count }) },
            onfail(e) { resolve({ ok: false, e }) },
        })
    })
}

describe('Rate limit (http 429)', () => {
    afterEach(() => {
        window.fetch = realFetch
    })

    it('#retries on its own and reports each backoff', async () => {
        stubChatList(2)
        const client = new Client({ endpoint, userId: 'vitalik', token: 'token' }, `rl-ok-${Date.now()}`)
        // the advised 1000ms is capped so the test stays fast
        client.rateLimitMaxBackoffMs = 100
        const rateLimited = []
        client.onratelimited = (retryAfterMs, attempt) => { rateLimited.push([retryAfterMs, attempt]) }

        const result = await sync(client)
        await client.shutdown()

        expect(result.ok).toBe(true)
        expect(result.count).toBe(1)
        expect(calls.length).toBe(3)
        expect(rateLimited.map(([, attempt]) => attempt)).toEqual([1, 2])
        expect(rateLimited.every(([ms]) => ms === 100)).toBe(true)
    })

    it('#gives up with a RateLimited error after maxRateLimitRetries', async () => {
        stubChatList(Number.MAX_SAFE_INTEGER)
        const client = new Client({ endpoint, userId: 'vitalik', token: 'token' }, `rl-fail-${Date.now()}`)
        client.rateLimitMaxBackoffMs = 100
        client.maxRateLimitRetries = 1
        const rateLimited = []
        client.onratelimited = (ms, attempt) => { rateLimited.push(attempt) }

        const result = await sync(client)
        await client.shutdown()

        expect(result.ok).toBe(false)
        expect(calls.length).toBe(2)
        expect(rateLimited).toEqual([1])
        const e = result.e
        expect(e).toBeInstanceOf(Error)
        expect(e.name).toBe('RateLimited')
        expect(e.code).toBe(429)
        expect(e.retryAfterMs).toBe(1000)
        expect(e.message).toContain('too many requests')
    })

    it('#other server errors keep the plain string form', async () => {
        stubChatList(Number.MAX_SAFE_INTEGER, 500)
        const client = new Client({ endpoint, userId: 'vitalik', token: 'token' }, `rl-500-${Date.now()}`)
        let rateLimited = 0
        client.onratelimited = () => { rateLimited += 1 }

        const result = await sync(client)
        await client.shutdown()

        expect(result.ok).toBe(false)
        expect(calls.length).toBe(1)
        expect(rateLimited).toBe(0)
        expect(typeof result.e).toBe('string')
        expect(result.e).toContain('internal server error')
    })
})
