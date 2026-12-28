### How intgrate with your project
1. Test rust library, the output dir is `crates/restsend-wasm/pkg`
    ```shell
    cd crates/restsend-wasm
    npm run test
    ```
2. Build the npm package, the output dir is `js`
    ```shell
    cd crates/restsend-wasm
    npm run deskchat
    ```
3. import `restsend_wasm.js` in your project
    ```javascript
    import restsendWasm from 'restsend_wasm.js';
    restsendWasm().then(m => {
        m.signin(endpoint, userId, password).then(info => {
            let client = new m.Client(info)
        })
    })
    ```

### Release to npm

`js/` is the wasm-pack output of `npm run deskchat`: `package.json` there is generated from
`Cargo.toml` (crate name -> package name, crate version -> package version) and `README.md` is a
copy of this file, so never edit them by hand. A release is:

```shell
# 1. bump `version` in crates/restsend-wasm/Cargo.toml
cd crates/restsend-wasm
npm run deskchat                 # 2. regenerates js/ (wasm, glue, d.ts, package.json, README)
git add ../../js                 # 3. commit the artifacts
cd ../../js
npm publish --access public --registry https://registry.npmjs.org/   # 4. publish restsend-wasm
```

The first build downloads two tools from `github.com` releases into `~/.cache/.wasm-pack/`: `wasm-bindgen`
(its version must equal the `wasm-bindgen` crate resolved in `Cargo.lock`) and binaryen's `wasm-opt`. When
`github.com` is not reachable, either put both on your `PATH` (wasm-pack prefers tools found there), or fetch
the same archives through a mirror such as `https://gh-proxy.com/<github url>` and unpack them where wasm-pack
expects them (it skips the download once the directory exists):

| tool        | release archive                                              | cache directory       | files to unpack                                   |
| ----------- | ------------------------------------------------------------ | --------------------- | ------------------------------------------------- |
| wasm-opt    | `WebAssembly/binaryen` `binaryen-version_<N>-<target>.tar.gz` | `wasm-opt-<hash>`     | `bin/wasm-opt`                                    |
| wasm-bindgen | `wasm-bindgen/wasm-bindgen` `wasm-bindgen-<v>-<target>.tar.gz` | `wasm-bindgen-<hash>` | `wasm-bindgen`, `wasm-bindgen-test-runner`        |

`<N>`, `<v>` and `<target>` come from wasm-pack's `install` module for your platform; `<hash>` is derived from
the archive URL. The simplest way to learn the exact names is one failed `npm run deskchat`: it leaves the
expected names behind as `~/.cache/.wasm-pack/*.lock`.

### Worker mode (recommended for heavy log sync)

This package now ships a ready-to-use Worker helper, so developers do not need to write
their own `postMessage` RPC plumbing.

```javascript
import { signin } from 'resetsend-sdk'
import { createWorkerClient } from 'resetsend-sdk/worker'

const info = await signin(endpoint, userId, password)
const client = await createWorkerClient(info, 'my-db')

// Same API shape as Client. syncChatLogs is routed to worker by default.
await client.syncChatLogs(topicId, undefined, {
    limit: 20,
    onsuccess: (r) => console.log(r.items.length),
})

await client.shutdown()
```

Notes:

1. Worker helper auto-falls back to main-thread client if worker init fails.
2. You can disable worker for a single call: `option.worker = false`.
3. Advanced: pass a custom worker URL in `createWorkerClient(info, dbName, { workerUrl })`.

### Rate limiting (HTTP 429)

When the server answers `429 Too Many Requests` (for example `/api/chat/list` right after a mass
reconnect), the sdk does not surface the error right away:

- it waits as advised by `Retry-After` / `retryAfterMs`, or backs off exponentially with jitter when the
  server sent no hint, and retries `syncConversations` on its own (default 3 times);
- every wait is reported through `client.onratelimited = (retryAfterMs, attempt) => {}` so the UI can show a hint;
- only once the retries are exhausted does the `onfail` callback receive a `RateLimited` error: an `Error` object with
  `name === 'RateLimited'`, `code === 429` and `retryAfterMs` (any other error stays a plain string).

```javascript
client.onratelimited = (retryAfterMs, attempt) => console.log(`rate limited, retry #${attempt} in ${retryAfterMs}ms`)
client.maxRateLimitRetries = 3        // 0 disables the automatic retries
client.rateLimitBaseBackoffMs = 1000  // first backoff step without a server hint, doubles per retry
client.rateLimitMaxBackoffMs = 30000  // upper bound of a single wait
```
