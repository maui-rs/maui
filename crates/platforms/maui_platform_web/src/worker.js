// This ES module is loaded by both the bindings and the dedicated worker.
// Install the listener only in a MAUI-owned worker, never in the host page.
const workerURL = new URL(import.meta.url)
workerURL.searchParams.set('maui-worker', '1')
if (typeof WorkerGlobalScope !== 'undefined' && self.location.href === import.meta.url &&
    new URL(import.meta.url).searchParams.has('maui-worker')) {
    self.onmessage = async ({ data: { url, module, memory, id } }) => {
        self.onmessage = null
        let instance
        try {
            const bindings = await import(url)
            instance = await bindings.default({ module_or_path: module, memory })
            if (typeof bindings.maui_worker_entry !== 'function') throw new Error('Missing MAUI worker entry')
            self.postMessage('ready')
            bindings.maui_worker_entry(id)
        } catch (error) {
            self.postMessage({ error: String(error) })
        } finally {
            try { instance?.__wbindgen_thread_destroy?.() } finally { self.close() }
        }
    }
}

export function startWorker(url, module, memory, name, id, complete) {
    new Promise((resolve, reject) => {
        const worker = new Worker(workerURL, { type: 'module', name })
        let ready = false
        function fail(error) {
            clearTimeout(timeout)
            if (ready) console.error('MAUI worker failed after startup', error)
            else reject(error)
        }
        // Dropping an unclaimed id is safe even if startup finishes late.
        const timeout = setTimeout(() => fail(new Error('Worker startup timed out')), 30000)
        worker.onerror = event => { event.preventDefault(); fail(event.message) }
        worker.onmessageerror = () => fail(new Error('Invalid worker message'))
        worker.onmessage = ({ data }) => {
            if (data === 'ready') {
                ready = true
                clearTimeout(timeout)
                resolve()
            } else fail(data.error)
        }
        try { worker.postMessage({ url, module, memory, id }) }
        catch (error) { worker.terminate(); fail(error) }
    }).then(() => complete(null), error => complete(String(error)))
}
