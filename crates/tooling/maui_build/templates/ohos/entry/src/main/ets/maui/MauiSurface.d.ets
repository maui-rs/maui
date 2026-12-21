// The MAUI build supplies the implementation in its staging directory.
import { UIContext } from '@kit.ArkUI'

export declare class MauiSurface extends XComponentController {
  static launch(url?: string): void
  static setForeground(visible: boolean): void
  static memoryWarning(): void
  static configure(): void
  back(): boolean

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

export declare function MauiCanvas(surface: MauiSurface): void
