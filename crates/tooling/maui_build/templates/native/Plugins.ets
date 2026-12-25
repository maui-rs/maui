import { common } from '@kit.AbilityKit'
import { UIContext } from '@kit.ArkUI'
/*imports*/
export interface PluginCall {
  id: number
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
export async function dispatch(call: PluginCall, ui: UIContext): Promise<string> {
  const reply = new Reply(call.id)
  try {
    reply.result = await invoke(call, ui.getHostContext() as common.UIAbilityContext, ui)
    return JSON.stringify(reply)
  } catch (error) {
    reply.result = null
    reply.error = (error as Error).message ?? 'Plugin failed'
    return JSON.stringify(reply)
  }
}
@Builder
export function PluginViews() {
/*views*/
}

export function detachPlugins(): void {
/*detach*/
}
