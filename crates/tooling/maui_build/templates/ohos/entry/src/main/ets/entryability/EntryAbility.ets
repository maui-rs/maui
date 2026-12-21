import { UIAbility, Want } from '@kit.AbilityKit'
import { window } from '@kit.ArkUI'
import { MauiSurface } from '../maui/MauiSurface'

export default class EntryAbility extends UIAbility {
  onCreate(want: Want): void { MauiSurface.launch(want.uri) }
  onNewWant(want: Want): void { MauiSurface.launch(want.uri) }
  onForeground(): void { MauiSurface.setForeground(true) }
  onBackground(): void { MauiSurface.setForeground(false) }
  onMemoryLevel(): void { MauiSurface.memoryWarning() }
  onConfigurationUpdate(): void { MauiSurface.configure() }

  onWindowStageCreate(stage: window.WindowStage): void {
    try {
      stage.loadContent('pages/Index').catch((error: Error) => console.error(error.message))
    } catch (error) {
      console.error('Failed to load MAUI page')
    }
  }
}
