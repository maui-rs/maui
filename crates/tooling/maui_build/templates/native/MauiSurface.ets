import { KeyCode, pointer } from '@kit.InputKit'
import { deviceInfo } from '@kit.BasicServicesKit'
import { common } from '@kit.AbilityKit'
import { FrameCallback, UIContext, window, display } from '@kit.ArkUI'
import { accessibility } from '@kit.AccessibilityKit'
import { pasteboard, BusinessError } from '@kit.BasicServicesKit'
import mauiHost from 'libmaui_app.so'
import { PluginCall, dispatch, PluginViews, detachPlugins } from './plugins/Plugins'

async function transferClipboard(command: number): Promise<void> {
  const id = Math.abs(command)
  if (!canIUse('SystemCapability.MiscServices.Pasteboard')) {
    mauiHost.clipboardResult(id, 1)
    MauiSurface.wake()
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
  } finally { MauiSurface.wake() }
}

interface EditingValue {
  text: string
  start: number
  end: number
  mark?: number[]
}

function roleFor(role: string): AccessibilityRoleType {
  switch (role) {
    case 'menu': return AccessibilityRoleType.MENU
    case 'menuitem': return AccessibilityRoleType.MENU_ITEM
    case 'option': return AccessibilityRoleType.OPTION
    case 'combobox': return AccessibilityRoleType.SELECT
    case 'dialog': return AccessibilityRoleType.DIALOG
    case 'progressbar': return AccessibilityRoleType.PROGRESS
    case 'tablist': return AccessibilityRoleType.TAB_BAR
    case 'tab':
    case 'button': return AccessibilityRoleType.BUTTON
    case 'img': return AccessibilityRoleType.IMAGE
    case 'link': return AccessibilityRoleType.HYPERLINK
    case 'list': return AccessibilityRoleType.LIST
    case 'listitem': return AccessibilityRoleType.LIST_ITEM
    case 'region': return AccessibilityRoleType.SCROLL
    case 'textbox': return AccessibilityRoleType.TEXT_INPUT
    case 'checkbox': return AccessibilityRoleType.CHECKBOX
    case 'radio': return AccessibilityRoleType.RADIO
    case 'switch': return AccessibilityRoleType.TOGGLER
    case 'slider': return AccessibilityRoleType.SLIDER
    default: return AccessibilityRoleType.TEXT
  }
}

interface SemanticNode {
  role: string
  id: string
  label: string
  value: string
  x: number
  y: number
  width: number
  height: number
  disabled: boolean
  description: string
  checked: boolean | null
  selected: boolean | null
  click: boolean
  focus: boolean
}

interface HostState {
  plugins: PluginCall[]
  cursor: string
  title: string | null
  operation: string | null
  size: number[] | null
  semantics: SemanticNode[] | null
  session: number
  editor: EditingValue | null
  keyboard: string
  autofill: string
  password: boolean
  multiline: boolean
  action: string
  back: boolean
}

class HostEvent {
  id?: string
  type: string = ''
  session: number = 0
  text: string = ''
  start: number = 0
  end: number = 0
  mark?: number[]
  key?: string
  down?: boolean
  url?: string
}

class Preferences {
  desktop: boolean = false
  fullscreen: boolean = false
  maximized: boolean = false
  clipboard: boolean = canIUse('SystemCapability.MiscServices.Pasteboard')
  accessibility: boolean = true
  reader: boolean = false
  reduce?: boolean
  type: string = 'settings'
  ime: boolean = canIUse('SystemCapability.ArkUI.ArkUI.Full')
  mobile: boolean = true
  insets: boolean = true
  memory: boolean = true
  urls: boolean = true
  scale: number = 1
  locale: string = ''
  dark: boolean = false
}

class Insets {
  type: string = 'insets'
  left: number = 0
  right: number = 0
  top: number = 0
  bottom: number = 0
  ime: number = 0
  radius: number = 0
}

function emit(event: HostEvent): void {
  mauiHost.host(JSON.stringify(event))
}

class DisplayTick extends FrameCallback {
  apply?: (state: HostState) => void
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
      const state = mauiHost.host()
      if (state) this.apply?.(JSON.parse(state) as HostState)
    }
  }
}

export class MauiSurface extends XComponentController {
  private static foreground: boolean = true
  static setForeground(visible: boolean): void {
    MauiSurface.foreground = visible
    const surface = MauiSurface.owner
    if (surface && !surface.disposed) surface.show(surface.visible)
  }
  private static owner?: MauiSurface
  private static pendingUrl?: string
  private currentWindow?: window.Window
  private backEnabled: boolean = false
  editor?: (state: HostState) => void

  static wake(): void { MauiSurface.owner?.tick.schedule() }
  static memoryWarning(): void { mauiHost.lifecycle(6) }
  static configure(): void { MauiSurface.owner?.settings() }
  static launch(url?: string): void {
    if (!url) return
    MauiSurface.pendingUrl = url
    MauiSurface.owner?.deliverUrl()
  }
  private deliverUrl(): void {
    if (!this.current || !MauiSurface.pendingUrl) return
    const event = new HostEvent()
    event.type = 'url'
    event.url = MauiSurface.pendingUrl
    emit(event)
    MauiSurface.pendingUrl = undefined
  }
  back(): boolean {
    if (!this.backEnabled || !this.tick.active || MauiSurface.owner !== this) return false
    const event = new HostEvent()
    event.type = 'back'
    emit(event)
    return true
  }
  private settings(): void {
    const configuration = (this.tick.context?.getHostContext() as common.UIAbilityContext)?.config
    if (!configuration || !this.current || MauiSurface.owner !== this) return
    const prefs = new Preferences()
    if (this.currentWindow && deviceInfo.deviceType === '2in1') {
      try {
        const status = this.currentWindow.getWindowStatus()
        prefs.desktop = true
        prefs.fullscreen = status === window.WindowStatusType.FULL_SCREEN
        prefs.maximized = status === window.WindowStatusType.MAXIMIZE
      } catch (_) {}
    }
    try {
      prefs.reader = accessibility.isOpenAccessibilitySync()
      if (deviceInfo.sdkApiVersion >= 23) prefs.reduce = accessibility.isAnimationReduceEnabledSync()
    } catch (_) {}
    prefs.scale = configuration.fontSizeScale ?? 1
    prefs.dark = configuration.colorMode === 0
    prefs.locale = configuration.language ?? ''
    mauiHost.host(JSON.stringify(prefs))
    this.updateInsets()
  }
  private updateInsets = (): void => {
    const win = this.currentWindow
    const ui = this.tick.context
    if (!win || !ui || !this.current || MauiSurface.owner !== this) return
    try {
      const inset = new Insets()
      const bounds = ui.getComponentUtils().getRectangleById('maui-display')
      if (deviceInfo.deviceType === 'wearable') {
        // The whole display is drawable. Rust chooses the safe rectangle or curved rows.
        let round = true
        try { round = display.getDefaultDisplaySync().screenShape === display.ScreenShape.ROUND } catch (_) {}
        if (round) inset.radius = ui.px2vp(Math.min(bounds.size.width, bounds.size.height)) / 2
      }
      const rect = win.getWindowProperties().windowRect
      const x = bounds.windowOffset.x
      const y = bounds.windowOffset.y
      const below = Math.max(0, rect.height - y - bounds.size.height)
      const after = Math.max(0, rect.width - x - bounds.size.width)
      const types: window.AvoidAreaType[] = [window.AvoidAreaType.TYPE_SYSTEM,
        window.AvoidAreaType.TYPE_CUTOUT, window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR]
      for (const type of types) {
        const area = win.getWindowAvoidArea(type)
        inset.top = Math.max(inset.top, ui.px2vp(area.topRect.height - y))
        inset.bottom = Math.max(inset.bottom, ui.px2vp(area.bottomRect.height - below))
        inset.left = Math.max(inset.left, ui.px2vp(area.leftRect.width - x))
        inset.right = Math.max(inset.right, ui.px2vp(area.rightRect.width - after))
      }
      inset.ime = ui.px2vp(Math.max(0, win.getWindowAvoidArea(window.AvoidAreaType.TYPE_KEYBOARD).bottomRect.height - below))
      mauiHost.host(JSON.stringify(inset))
    } catch (_) {
      // An XComponent may disappear before the last window notification.
    }
  }

  private cursor: string = ''
  private willClose = async (): Promise<boolean> => {
    if (this.disposed || MauiSurface.owner !== this) return false
    return !mauiHost.shouldClose()
  }
  private statusChanged = (): void => { this.settings() }
  private applyWindow(state: HostState): void {
    const win = this.currentWindow
    const ui = this.tick.context
    if (!win || !ui || deviceInfo.deviceType !== '2in1') return
    try {
      if (canIUse('SystemCapability.MultimodalInput.Input.Pointer') && this.cursor !== state.cursor) {
        this.cursor = state.cursor
        let shape = pointer.PointerStyle.DEFAULT
        switch (state.cursor) {
          case 'PointingHand': shape = pointer.PointerStyle.HAND_POINTING; break
          case 'IBeam': shape = pointer.PointerStyle.TEXT_CURSOR; break
          case 'Crosshair': shape = pointer.PointerStyle.CROSS; break
          case 'ResizeLeftRight': shape = pointer.PointerStyle.WEST_EAST; break
          case 'ResizeUpDown': shape = pointer.PointerStyle.NORTH_SOUTH; break
          case 'OperationNotAllowed': shape = pointer.PointerStyle.CURSOR_FORBID; break
        }
        pointer.setPointerStyle(win.getWindowProperties().id, shape).catch((e: Error) => console.warn(e.message))
      }
      if (state.title !== null) win.setWindowTitle(state.title).catch((e: Error) => console.warn(e.message))
      if (state.operation === 'fullscreen') win.maximize(window.MaximizePresentation.ENTER_IMMERSIVE)
        .catch((e: Error) => console.warn(e.message))
      if (state.operation === 'restore') win.recover().catch((e: Error) => console.warn(e.message))
      if (state.size) {
        win.resize(Math.round(ui.vp2px(state.size[0])), Math.round(ui.vp2px(state.size[1])))
          .catch((e: Error) => console.warn(e.message))
      }
      if (state.operation === 'minimize') win.minimize().catch((e: Error) => console.warn(e.message))
      if (state.operation === 'zoom') {
        const zoom = win.getWindowStatus() === window.WindowStatusType.MAXIMIZE ? win.recover() : win.maximize()
        zoom.catch((e: Error) => console.warn(e.message))
      }
    } catch (_) {
      this.cursor = ''
    }
  }
  private disposed: boolean = false

  private readonly preferenceChanged = (): void => { this.settings() }
  private readonly windowEvent = (event: window.WindowEventType): void => {
    if (this.disposed || MauiSurface.owner !== this) return
    if (event === window.WindowEventType.WINDOW_ACTIVE) mauiHost.lifecycle(7)
    if (event === window.WindowEventType.WINDOW_INACTIVE) mauiHost.lifecycle(8)
    this.tick.schedule()
  }

  appear(context: UIContext): void {
    MauiSurface.owner = this
    this.disposed = false
    this.tick.context = context
    try { accessibility.on('accessibilityStateChange', this.preferenceChanged) } catch (_) {}
    if (deviceInfo.sdkApiVersion >= 23) {
      try { accessibility.onAnimationReduceStateChange(this.preferenceChanged) } catch (_) {}
    }
    mauiHost.registerWake(() => MauiSurface.wake())
    this.tick.apply = (state: HostState) => {
      for (const call of state.plugins) {
        dispatch(call, context).then((result: string) => {
          if (result.length > 0 && !this.disposed && MauiSurface.owner === this) {
            mauiHost.host(result)
            MauiSurface.wake()
          }
        })
      }
      this.backEnabled = state.back
      this.applyWindow(state)
      this.editor?.(state)
    }
    const host = context.getHostContext()
    if (host) {
      window.getLastWindow(host).then((win: window.Window) => {
        if (this.disposed || MauiSurface.owner !== this) return
        this.currentWindow = win
        try { win.on('windowEvent', this.windowEvent) } catch (_) {}
        this.settings()
        if (deviceInfo.deviceType === '2in1') {
          win.on('windowStatusChange', this.statusChanged)
          try { win.on('windowWillClose', this.willClose) } catch (_) {}
        }
        win.on('avoidAreaChange', this.updateInsets)
        this.updateInsets()
      }).catch(() => {})
    }
  }

  disappear(): void {
    this.disposed = true
    if (MauiSurface.owner === this) {
      mauiHost.host('{"type":"pluginDisconnect"}')
      detachPlugins()
    }
    try { this.currentWindow?.off('windowEvent', this.windowEvent) } catch (_) {}
    try { accessibility.off('accessibilityStateChange', this.preferenceChanged) } catch (_) {}
    if (deviceInfo.sdkApiVersion >= 23) {
      try { accessibility.offAnimationReduceStateChange(this.preferenceChanged) } catch (_) {}
    }
    if (deviceInfo.deviceType === '2in1') {
      try { this.currentWindow?.off('windowWillClose', this.willClose) } catch (_) {}
      try { this.currentWindow?.off('windowStatusChange', this.statusChanged) } catch (_) {}
    }
    this.currentWindow?.off('avoidAreaChange', this.updateInsets)
    this.currentWindow = undefined
    this.tick.apply = undefined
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
      this.tick.schedule()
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
    this.tick.schedule()
    mauiHost.pointer(action, button, event.x, event.y, this.flags(event), 0, 0)
  }

  leave(): void {
    if (this.tick.active && MauiSurface.owner === this) {
      mauiHost.pointer(3, -1, 0, 0, 0, 0, 0)
      this.tick.schedule()
    }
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
    this.tick.schedule()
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
    this.tick.schedule()
    mauiHost.key(event.type === KeyType.Down, event.keyCode, event.unicode ?? 0, flags)
    return true
  }

  resetInput(): void {
    if (MauiSurface.owner === this) { mauiHost.resetInput(); this.tick.schedule() }
  }

  touch(event: TouchEvent): void {
    // ArkUI also sends a synthetic touch for a primary mouse click.
    if (event.source === SourceType.Mouse) return
    const context = this.tick.context
    if (!context || this.disposed || MauiSurface.owner !== this) return
    const action = event.type === TouchType.Down ? 0 : event.type === TouchType.Up ? 1 :
      event.type === TouchType.Move ? 2 : 3
    for (const point of event.changedTouches) {
      this.tick.schedule()
      mauiHost.touch(action, point.id, context.vp2px(point.x), context.vp2px(point.y), event.timestamp)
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
      this.settings()
      this.deliverUrl()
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
    this.tick.active = MauiSurface.foreground && visible && this.current.length > 0
    mauiHost.lifecycle(visible ? 9 : 10)
    if (MauiSurface.foreground) {
      mauiHost.lifecycle(4)
      mauiHost.lifecycle(1)
    } else {
      mauiHost.lifecycle(5)
    }
    this.tick.schedule()
  }
}

// Keep a peer while a node moves or its value changes, preserving native reader focus.
@Observed
class SemanticPeer {
  node: SemanticNode
  constructor(node: SemanticNode) { this.node = node }
}

@Component
struct MauiSemanticControl {
  @ObjectLink peer: SemanticPeer

  build() {
    Text('').width(this.peer.node.width).height(this.peer.node.height)
      .position({x: this.peer.node.x, y: this.peer.node.y})
      .hitTestBehavior(HitTestMode.None)
      .accessibilityLevel('yes')
      .accessibilityRole(roleFor(this.peer.node.role))
      .accessibilityText(this.peer.node.label + ' ' + this.peer.node.value)
      .accessibilityDescription(this.peer.node.description)
      .accessibilityChecked(this.peer.node.checked ?? undefined)
      .accessibilitySelected(this.peer.node.selected ?? undefined)
      .enabled(!this.peer.node.disabled)
      .onClick(() => {
        if (!this.peer.node.click && !this.peer.node.focus) return
        const event = new HostEvent()
        event.type = 'semantics'
        event.id = this.peer.node.id
        emit(event)
      })
  }
}

@Component
struct MauiEditor {
  @State nodes: SemanticPeer[] = []
  surface: MauiSurface = new MauiSurface()
  private controller?: TextInputController
  private area?: TextAreaController
  @State multiline: boolean = false
  private active: number = -1
  private queuedSession: number = -1
  private selectionStart: number = 0
  private selectionEnd: number = 0
  private preview?: number[]
  @State value: string = ''
  @State kind: InputType = InputType.Normal
  @State fillType: ContentType | undefined = undefined
  private autofillType(token: string): ContentType | undefined {
    switch (token) {
      case 'username': return ContentType.USER_NAME
      case 'current-password': return ContentType.PASSWORD
      case 'new-password': return ContentType.NEW_PASSWORD
      case 'name': return ContentType.PERSON_FULL_NAME
      case 'given-name': return ContentType.PERSON_FIRST_NAME
      case 'family-name': return ContentType.PERSON_LAST_NAME
      case 'email': return ContentType.EMAIL_ADDRESS
      case 'tel': return ContentType.FULL_PHONE_NUMBER
      case 'street-address': return ContentType.FULL_STREET_ADDRESS
      case 'country': return ContentType.COUNTRY_ADDRESS
      case 'address-level1': return ContentType.PROVINCE_ADDRESS
      case 'address-level2': return ContentType.CITY_ADDRESS
      case 'cc-number': return ContentType.BANK_CARD_NUMBER
      default: return undefined
    }
  }
  @State action: EnterKeyType = EnterKeyType.Done

  aboutToAppear(): void {
    if (canIUse('SystemCapability.ArkUI.ArkUI.Full')) {
      this.controller = new TextInputController()
      this.area = new TextAreaController()
    }
    this.surface.editor = (state: HostState) => {
      if (state.semantics) {
        const current = new Map<string, SemanticPeer>()
        this.nodes.forEach((peer: SemanticPeer) => { current.set(peer.node.id, peer) })
        this.nodes = state.semantics.map((node: SemanticNode): SemanticPeer => {
          const existing = current.get(node.id)
          if (!existing) return new SemanticPeer(node)
          existing.node = node
          return existing
        })
      }
      if (!this.controller || !this.area) return
      const edit = state.editor
      if (!edit) {
        if (this.active >= 0) {
          this.active = -1
          this.fillType = undefined
          this.preview = undefined
          this.value = ''
          if (this.multiline) this.area?.stopEditing()
          else this.controller?.stopEditing()
          this.getUIContext().getFocusController().requestFocus('maui-display')
        }
        return
      }
      const reset = this.active !== state.session || this.multiline !== state.multiline
      this.multiline = state.multiline
      this.active = state.session
      if (reset) this.preview = undefined
      if (this.preview && !reset) return
      this.fillType = this.autofillType(state.autofill)
      this.kind = state.password ? InputType.Password : state.keyboard === 'numeric' ? InputType.Number :
        state.keyboard === 'decimal' ? InputType.NUMBER_DECIMAL : state.keyboard === 'email' ? InputType.Email :
        state.keyboard === 'tel' ? InputType.PhoneNumber : InputType.Normal
      this.action = state.action === 'Search' ? EnterKeyType.Search : state.action === 'Next' ? EnterKeyType.Next :
        state.action === 'Previous' ? EnterKeyType.PREVIOUS : state.action === 'Go' ? EnterKeyType.Go :
        state.action === 'Send' ? EnterKeyType.Send :
        this.multiline && state.action !== 'Done' ? EnterKeyType.NEW_LINE : EnterKeyType.Done
      if (this.value !== edit.text) this.value = edit.text
      if (reset || this.selectionStart !== edit.start || this.selectionEnd !== edit.end) {
        this.selectionStart = edit.start
        this.selectionEnd = edit.end
        setTimeout(() => {
          if (state.session !== this.active || state.multiline !== this.multiline) return
          this.getUIContext().getFocusController().requestFocus(this.multiline ? 'maui-textarea' : 'maui-input')
          if (this.multiline) this.area?.setTextSelection(edit.start, edit.end)
          else this.controller?.setTextSelection(edit.start, edit.end)
        }, 0)
      }
    }
  }
  aboutToDisappear(): void {
    this.surface.editor = undefined
    this.active = -1
  }

  private publish(confirm: boolean): void {
    if (this.active < 0) return
    this.queuedSession = -1
    const event = new HostEvent()
    event.type = confirm ? 'confirm' : 'edit'
    event.session = this.active
    event.text = this.value
    event.start = Math.max(0, Math.min(this.selectionStart, this.value.length))
    event.end = Math.max(event.start, Math.min(this.selectionEnd, this.value.length))
    event.mark = this.preview
    emit(event)
  }

  private changed(): void {
    if (this.queuedSession === this.active || this.active < 0) return
    const session = this.active
    this.queuedSession = session
    setTimeout(() => {
      if (this.active === session && this.queuedSession === session) this.publish(false)
    }, 0)
  }

  private updateText(value: string, preview?: PreviewText): void {
    if (preview && preview.value.length > 0) {
      const start = Math.max(0, Math.min(preview.offset, value.length))
      this.preview = [start, start + preview.value.length]
      this.value = value.slice(0, start) + preview.value + value.slice(start)
      this.selectionStart = start + preview.value.length
      this.selectionEnd = this.selectionStart
    } else {
      this.preview = undefined
      this.value = value
    }
    this.changed()
  }

  private updateSelection(start: number, end: number): void {
    this.selectionStart = Math.min(start, end)
    this.selectionEnd = Math.max(start, end)
    this.changed()
  }

  private navigate(event: KeyEvent): boolean {
    if (event.keyCode !== KeyCode.KEYCODE_TAB || this.preview) return false
    if (event.type === KeyType.Down) this.publish(false)
    return this.surface.key(event)
  }

  build() {
    Stack({alignContent: Alignment.TopStart}) {
      ForEach(this.nodes, (peer: SemanticPeer) => {
        MauiSemanticControl({peer: peer})
      }, (peer: SemanticPeer) => peer.node.id)
      if (this.multiline && this.area) {
        TextArea({text: this.value, controller: this.area})
          .id('maui-textarea').width(1).height(1).opacity(0).padding(0)
          .enterKeyType(this.action).accessibilityLevel('no').enablePreviewText(true)
          .onChange((value: string, preview?: PreviewText) => this.updateText(value, preview))
          .onTextSelectionChange((start: number, end: number) => this.updateSelection(start, end))
          .onKeyEvent((event: KeyEvent) => this.navigate(event))
          .onSubmit(() => {
            if (this.action !== EnterKeyType.NEW_LINE) this.publish(true)
          })
      } else if (this.controller) {
        TextInput({text: this.value, controller: this.controller})
          .id('maui-input').width(1).height(1).opacity(0).padding(0)
          .enableAutoFill(this.fillType !== undefined)
          .contentType(this.fillType ?? ContentType.USER_NAME)
          .type(this.kind).enterKeyType(this.action).showPasswordIcon(false)
          .accessibilityLevel('no').enablePreviewText(true)
          .onChange((value: string, preview?: PreviewText) => this.updateText(value, preview))
          .onTextSelectionChange((start: number, end: number) => this.updateSelection(start, end))
          .onKeyEvent((event: KeyEvent) => this.navigate(event))
          .onSubmit(() => this.publish(true))
      }
    }.width('100%').height('100%').hitTestBehavior(HitTestMode.Transparent)
  }
}

@Builder
export function MauiCanvas(surface: MauiSurface) {
  MauiEditor({surface: surface})
  XComponent({ id: 'maui', type: XComponentType.SURFACE, controller: surface })
    .id('maui-display').width('100%').height('100%')
    .focusable(true).defaultFocus(true)
    /*__CROWN_INPUT__*/
    .onTouch((event: TouchEvent) => surface.touch(event))
    .onHover((inside: boolean) => { if (!inside) surface.leave() })
    .onMouse((event: MouseEvent) => surface.mouse(event))
    .onAxisEvent((event: AxisEvent) => surface.axis(event))
    .onKeyEvent((event: KeyEvent) => surface.key(event))
    .onBlur(() => surface.resetInput())
  PluginViews()
}
