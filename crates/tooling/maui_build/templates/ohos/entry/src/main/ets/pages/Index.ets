import { MauiCanvas, MauiSurface } from '../maui/MauiSurface'

@Entry
@Component
struct Index {
  private surface: MauiSurface = new MauiSurface()
  aboutToAppear(): void {
    this.surface.appear(this.getUIContext())
  }
  onPageShow(): void { this.surface.setVisible(true) }
  onPageHide(): void { this.surface.setVisible(false) }
  onBackPress(): boolean { return this.surface.back() }
  aboutToDisappear(): void { this.surface.disappear() }

  build() {
    Stack() {
      MauiCanvas(this.surface)
    }.width('100%').height('100%')
  }
}
