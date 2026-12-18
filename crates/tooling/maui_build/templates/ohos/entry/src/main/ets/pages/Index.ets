import { MauiSurface } from '../maui/MauiSurface'

@Entry
@Component
struct Index {
  private surface: MauiSurface = new MauiSurface()
  aboutToAppear(): void { this.surface.appear(this.getUIContext()) }
  onPageShow(): void { this.surface.setVisible(true) }
  onPageHide(): void { this.surface.setVisible(false) }
  aboutToDisappear(): void { this.surface.disappear() }

  build() {
    Stack() {
      XComponent({ id: 'maui', type: XComponentType.SURFACE, controller: this.surface })
        .width('100%').height('100%')
        .onTouch((event: TouchEvent) => this.surface.touch(event))
    }.width('100%').height('100%')
  }
}
