// The MAUI build supplies the implementation in its staging directory.
import { UIContext } from '@kit.ArkUI'

export declare class MauiSurface extends XComponentController {
  appear(context: UIContext): void
  disappear(): void
  setVisible(visible: boolean): void
  crown(delta: number): void
  touch(event: TouchEvent): void
  leave(): void
  mouse(event: MouseEvent): void
  axis(event: AxisEvent): void
  key(event: KeyEvent): boolean
  resetInput(): void
}

export declare function MauiCanvas(surface: MauiSurface, extent: string): void
