// The MAUI build supplies the implementation in its staging directory.
import { UIContext } from '@kit.ArkUI'

export declare class MauiSurface extends XComponentController {
  appear(context: UIContext): void
  disappear(): void
  setVisible(visible: boolean): void
  touch(event: TouchEvent): void
}
