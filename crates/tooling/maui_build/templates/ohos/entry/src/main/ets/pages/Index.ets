import { display } from '@kit.ArkUI'
import { deviceInfo } from '@kit.BasicServicesKit'
import { MauiCanvas, MauiSurface } from '../maui/MauiSurface'

@Entry
@Component
struct Index {
  private surface: MauiSurface = new MauiSurface()
  private readonly watch: boolean = deviceInfo.deviceType === 'wearable'
  @State private extent: string = '100%'

  aboutToAppear(): void {
    if (this.watch) {
      // Keep the default rectangular content inside the circular screen.
      try {
        if (display.getDefaultDisplaySync().screenShape === display.ScreenShape.ROUND) {
          this.extent = '70.71%'
        }
      } catch (_) {
        this.extent = '70.71%'
      }
    }
    this.surface.appear(this.getUIContext())
  }
  onPageShow(): void { this.surface.setVisible(true) }
  onPageHide(): void { this.surface.setVisible(false) }
  aboutToDisappear(): void { this.surface.disappear() }

  build() {
    Stack() {
      MauiCanvas(this.surface, this.extent)
    }.width('100%').height('100%')
  }
}
