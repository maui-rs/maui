import deviceInfo from '@ohos.deviceInfo'
import { common } from '@kit.AbilityKit'
import { UIContext } from '@kit.ArkUI'

export async function invoke(method: string, args: Object[], context: common.UIAbilityContext, ui: UIContext): Promise<Object | null> {
  if (method === 'operatingSystem') return deviceInfo.osFullName
  throw new Error('Unknown method ' + method)
}
