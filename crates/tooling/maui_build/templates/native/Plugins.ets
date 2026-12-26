import { common } from '@kit.AbilityKit'
import { UIContext } from '@kit.ArkUI'
import { BusinessError } from '@kit.BasicServicesKit'
import mauiHost from 'libmaui_app.so'
/*imports*/
export interface PluginCall {
  id: number
  cancel?: boolean
  buffer?: number
  plugin: string
  method: string
  args: Object[]
}
class Reply {
  type: string = 'plugin'
  id: number
  error?: string
  result?: Object | null
  constructor(id: number) { this.id = id }
}
async function invoke(call: PluginCall, context: common.UIAbilityContext, ui: UIContext): Promise<Object | null> {
  switch (call.plugin) {
/*cases*/
    default: throw new Error('Unknown plugin ' + call.plugin)
  }
}
export function emit(plugin: string, topic: string, value: Object | null): void {
  mauiHost.host(JSON.stringify({type: 'plugin', plugin: plugin, topic: topic, value: value}))
}
const cancellations: Map<number, () => void> = new Map()
let dispatching: number | undefined = undefined
export function onCancel(cleanup: () => void): void {
  const id = dispatching
  if (id === undefined) throw new Error('Register cancellation before awaiting')
  const previous = cancellations.get(id)
  cancellations.set(id, () => { try { cleanup() } finally { if (previous) previous() } })
}
function cancel(cleanup: () => void): void {
  try { cleanup() } catch (error) { console.warn('MAUI plugin cancellation failed', (error as Error).message) }
}
export async function dispatch(call: PluginCall, ui: UIContext): Promise<string> {
  if (call.cancel) {
    const cleanup = cancellations.get(call.id)
    cancellations.delete(call.id)
    if (cleanup) cancel(cleanup)
    return ''
  }
  const reply = new Reply(call.id)
  try {
    const slot = call.buffer
    if (slot) call.args.push(mauiHost.takePluginBuffer(slot))
    dispatching = call.id
    const pending = invoke(call, ui.getHostContext() as common.UIAbilityContext, ui)
    dispatching = undefined
    const value = await pending
    if (slot && value instanceof ArrayBuffer) {
      mauiHost.replyPluginBuffer(slot, value)
      reply.result = null
    } else {
      reply.result = value
    }
    return JSON.stringify(reply)
  } catch (error) {
    reply.result = null
    const reason = error as BusinessError
    const message = reason.message ?? 'Plugin failed'
    reply.error = reason.code === undefined ? message :
      JSON.stringify({ code: String(reason.code), message: message })
    return JSON.stringify(reply)
  } finally { dispatching = undefined; cancellations.delete(call.id) }
}
@Builder
export function PluginViews() {
/*views*/
}

export function detachPlugins(): void {
  cancellations.forEach((cleanup: () => void) => cancel(cleanup))
  cancellations.clear()
/*detach*/
}
