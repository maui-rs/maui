import { FrameCallback, UIContext } from '@kit.ArkUI'
import mauiHost from 'libmaui_app.so'

class DisplayTick extends FrameCallback {
  active: boolean = false
  pending: boolean = false
  context?: UIContext

  schedule(): void {
    if (!this.active || this.pending || !this.context) return
    this.pending = true
    this.context.postFrameCallback(this)
  }
  onFrame(time: number): void {
    this.pending = false
    if (this.active) {
      mauiHost.frame()
      this.schedule()
    }
  }
}

export class MauiSurface extends XComponentController {
  private static owner?: MauiSurface
  private disposed: boolean = false

  appear(context: UIContext): void {
    MauiSurface.owner = this
    this.disposed = false
    this.tick.context = context
  }

  disappear(): void {
    this.disposed = true
    this.current = ''
    this.tick.active = false
    this.tick.context = undefined
    setTimeout(() => {
      if (this.disposed && MauiSurface.owner === this) {
        MauiSurface.owner = undefined
        mauiHost.lifecycle(3)
      }
    }, 0)
  }

  setVisible(visible: boolean): void {
    setTimeout(() => {
      if (!this.disposed && MauiSurface.owner === this) this.show(visible)
    }, 0)
  }

  touch(event: TouchEvent): void {
    const context = this.tick.context
    if (!context || this.disposed || MauiSurface.owner !== this) return
    const action = event.type === TouchType.Down ? 0 : event.type === TouchType.Up ? 1 :
      event.type === TouchType.Move ? 2 : 3
    for (const point of event.changedTouches) {
      mauiHost.touch(action, point.id, context.vp2px(point.x), context.vp2px(point.y))
    }
  }

  tick: DisplayTick = new DisplayTick()
  current: string = ''
  visible: boolean = true
  onSurfaceCreated(id: string): void { this.current = id }
  onSurfaceChanged(id: string, rect: SurfaceRect): void {
    const scale = this.tick.context?.vp2px(1) ?? 1
    setTimeout(() => {
      if (this.disposed || MauiSurface.owner !== this || id !== this.current || rect.surfaceWidth < 1 || rect.surfaceHeight < 1) return
      if (!mauiHost.connect(id, rect.surfaceWidth, rect.surfaceHeight, scale)) {
        throw new Error('Could not attach MAUI to XComponent')
      }
      this.show(this.visible)
    }, 0)
  }
  onSurfaceDestroyed(id: string): void {
    if (this.current !== id) return
    this.current = ''
    this.tick.active = false
    if (MauiSurface.owner === this) mauiHost.lifecycle(2)
  }
  show(visible: boolean): void {
    this.visible = visible
    this.tick.active = visible && this.current.length > 0
    mauiHost.lifecycle(visible ? 1 : 0)
    this.tick.schedule()
  }
}
