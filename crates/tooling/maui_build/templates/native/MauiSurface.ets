import { FrameCallback, UIContext } from '@kit.ArkUI'
import { pasteboard, BusinessError } from '@kit.BasicServicesKit'
import mauiHost from 'libmaui_app.so'

async function transferClipboard(command: number): Promise<void> {
  const id = Math.abs(command)
  if (!canIUse('SystemCapability.MiscServices.Pasteboard')) {
    mauiHost.clipboardResult(id, 1)
    return
  }
  try {
    const board = pasteboard.getSystemPasteboard()
    if (command < 0) {
      const text = mauiHost.clipboardText()
      if (text === undefined) {
        mauiHost.clipboardResult(id, 4)
        return
      }
      await board.setData(pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, text))
      mauiHost.clipboardResult(id, 0)
    } else {
      /*__READ_PASTEBOARD__*/
    }
  } catch (error) {
    const code = (error as BusinessError).code
    mauiHost.clipboardResult(id, code === 201 || code === 27787278 ? 2 : 4)
  }
}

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
      const command = mauiHost.frame()
      if (command !== 0) transferClipboard(command)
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

  crown(delta: number): void {
    if (!this.disposed && this.tick.active && MauiSurface.owner === this) {
      mauiHost.crown(delta)
    }
  }

  private flags(event: BaseEvent | KeyEvent): number {
    return (event.getModifierKeyState?.(['Ctrl']) ? 1 : 0) |
      (event.getModifierKeyState?.(['Alt']) ? 2 : 0) |
      (event.getModifierKeyState?.(['Shift']) ? 4 : 0)
  }

  mouse(event: MouseEvent): void {
    if (!this.tick.active || MauiSurface.owner !== this) return
    const action = event.action === MouseAction.Press ? 0 : event.action === MouseAction.Release ? 1 : 2
    const button = event.button === MouseButton.Left ? 0 : event.button === MouseButton.Right ? 1 :
      event.button === MouseButton.Middle ? 2 : event.button === MouseButton.Back ? 3 :
      event.button === MouseButton.Forward ? 4 : -1
    mauiHost.pointer(action, button, event.x, event.y, this.flags(event), 0, 0)
  }

  leave(): void {
    if (this.tick.active && MauiSurface.owner === this) mauiHost.pointer(3, -1, 0, 0, 0, 0, 0)
  }

  axis(event: AxisEvent): void {
    // ArkUI repeats the same wheel delta on BEGIN, UPDATE and END.
    if (event.action !== AxisAction.UPDATE) return
    const context = this.tick.context
    if (!context || !this.tick.active || MauiSurface.owner !== this) return
    // Touchpads report physical pixels. One 15-degree wheel notch scrolls 48 vp.
    const scale = event.sourceTool === SourceTool.TOUCHPAD ? context.px2vp(1) : 48 / 15
    const dx = -event.getHorizontalAxisValue() * scale
    const dy = -event.getVerticalAxisValue() * scale
    const flags = this.flags(event)
    const horizontal = (flags & 4) !== 0 && dx === 0
    mauiHost.pointer(4, -1, event.x, event.y, flags, horizontal ? dy : dx, horizontal ? 0 : dy)
  }

  key(event: KeyEvent): boolean {
    if (!this.tick.active || MauiSurface.owner !== this) return false
    if (event.type !== KeyType.Down && event.type !== KeyType.Up) {
      this.resetInput()
      return false
    }
    // Leave system controls (back, power, volume) with the host.
    if (event.keyCode < 2000 && !event.unicode) return false
    const flags = this.flags(event) | (event.isCapsLockOn ? 8 : 0)
    mauiHost.key(event.type === KeyType.Down, event.keyCode, event.unicode ?? 0, flags)
    return true
  }

  resetInput(): void {
    if (MauiSurface.owner === this) mauiHost.resetInput()
  }

  touch(event: TouchEvent): void {
    // ArkUI also sends a synthetic touch for a primary mouse click.
    if (event.source === SourceType.Mouse) return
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
  private revision: number = 0
  visible: boolean = true
  onSurfaceCreated(id: string): void { this.current = id }
  onSurfaceChanged(id: string, rect: SurfaceRect): void {
    // Coalesce stale geometry callbacks during a live PC window resize.
    const revision = ++this.revision
    const scale = this.tick.context?.vp2px(1) ?? 1
    setTimeout(() => {
      if (this.disposed || MauiSurface.owner !== this || revision !== this.revision || id !== this.current ||
        rect.surfaceWidth < 1 || rect.surfaceHeight < 1) return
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

@Builder
export function MauiCanvas(surface: MauiSurface, extent: string) {
  XComponent({ id: 'maui', type: XComponentType.SURFACE, controller: surface })
    .width(extent).height(extent)
    .focusable(true).defaultFocus(true)
    /*__CROWN_INPUT__*/
    .onTouch((event: TouchEvent) => surface.touch(event))
    .onHover((inside: boolean) => { if (!inside) surface.leave() })
    .onMouse((event: MouseEvent) => surface.mouse(event))
    .onAxisEvent((event: AxisEvent) => surface.axis(event))
    .onKeyEvent((event: KeyEvent) => surface.key(event))
    .onBlur(() => surface.resetInput())
}
