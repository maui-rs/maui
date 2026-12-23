import UIKit
import Metal
import QuartzCore

private final class TVPeer: UIAccessibilityElement {
    var node = ""
    override func accessibilityIncrement() {
        Host.send(["type":"semantics", "id":node, "action":"increment"])
    }
    override func accessibilityDecrement() {
        Host.send(["type":"semantics", "id":node, "action":"decrement"])
    }
    override func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        let action: String
        switch direction {
        case .up: action = "up"
        case .down: action = "down"
        case .left: action = "left"
        case .right: action = "right"
        default: return false
        }
        guard actions.contains(action) else { return false }
        Host.send(["type":"semantics", "id":node, "action":action])
        return true
    }
    var actions: [String] = []
    override func accessibilityActivate() -> Bool {
        Host.send(["type":"semantics", "id":node])
        return true
    }
}

@MainActor private final class TVSurface: UIView, UITextFieldDelegate {
    override class var layerClass: AnyClass { CAMetalLayer.self }
    override var canBecomeFocused: Bool { true }
    private var displayLink: CADisplayLink?
    static weak var current: TVSurface?
    private let field = UITextField()
    private var session: Int?
    private var peers = [String: TVPeer]()

    private func settings() {
        Host.settings(dark: traitCollection.userInterfaceStyle == .dark,
                      scale: UIFontMetrics.default.scaledValue(for: 1),
                      rtl: effectiveUserInterfaceLayoutDirection == .rightToLeft,
                      reduce: UIAccessibility.isReduceMotionEnabled, contrast: UIAccessibility.isDarkerSystemColorsEnabled,
                      reader: UIAccessibility.isVoiceOverRunning || UIAccessibility.isSwitchControlRunning)
        let area = safeAreaInsets
        Host.send(["type":"insets","top":area.top,"left":area.left,"right":area.right,"bottom":area.bottom])
    }
    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        settings()
    }
    override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        settings()
    }
    @objc private func editorChanged() {
        guard let session else { return }
        let text = field.text ?? ""
        let mark = field.markedTextRange.map { r in
            [field.offset(from: field.beginningOfDocument, to: r.start),
             field.offset(from: field.beginningOfDocument, to: r.end)]
        }
        if let r = field.selectedTextRange {
            Host.edit(text, session: session, start: field.offset(from: field.beginningOfDocument, to: r.start),
                      end: field.offset(from: field.beginningOfDocument, to: r.end), mark: mark)
        } else { Host.edit(text, session: session, mark: mark) }
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        guard let session, field.markedTextRange == nil else { return false }
        let range = field.selectedTextRange
        Host.edit(field.text ?? "", session: session,
                  start: range.map { field.offset(from: field.beginningOfDocument, to: $0.start) },
                  end: range.map { field.offset(from: field.beginningOfDocument, to: $0.end) },
                  confirm: true)
        return false
    }
    @objc private func editorEnded() {
        if let session { Host.send(["type":"dismiss","session":session]) }
        session = nil
    }
    private func update(_ state: HostState) {
        if let nodes = state.semantics {
            var next = [String: TVPeer]()
            accessibilityElements = nodes.map { node in
                let peer = peers[node.id] ?? TVPeer(accessibilityContainer: self)
                peer.node = node.id
                peer.accessibilityLabel = node.label
                peer.accessibilityValue = node.value
                peer.accessibilityHint = node.description
                peer.actions = node.actions
                switch node.role {
                case "link": peer.accessibilityTraits = .link
                case "img": peer.accessibilityTraits = .image
                case "heading": peer.accessibilityTraits = .header
                default: peer.accessibilityTraits = node.click || node.focus ? .button : .staticText
                }
                if node.adjustable { peer.accessibilityTraits.insert(.adjustable) }
                if node.selected == true || node.checked == true { peer.accessibilityTraits.insert(.selected) }
                if node.disabled { peer.accessibilityTraits.insert(.notEnabled) }
                peer.accessibilityFrameInContainerSpace = CGRect(x: node.x, y: node.y, width: node.width, height: node.height)
                next[node.id] = peer
                return peer
            }
            peers = next
        }
        if let edit = state.editor {
            field.isSecureTextEntry = state.password
            switch state.action {
            case "Search": field.returnKeyType = .search
            case "Next": field.returnKeyType = .next
            case "Send": field.returnKeyType = .send
            case "Go": field.returnKeyType = .go
            default: field.returnKeyType = .done
            }
            if field.text != edit.text { field.text = edit.text }
            if session != state.session {
                session = state.session
                field.becomeFirstResponder()
            }
        } else if session != nil {
            session = nil
            field.resignFirstResponder()
            field.text = nil
        }
    }


    override func didMoveToWindow() {
        displayLink?.invalidate()
        displayLink = nil
        guard window != nil else { return }
        Self.current = self
        if field.superview == nil {
            field.frame = CGRect(x: -2, y: 0, width: 1, height: 1)
            field.isAccessibilityElement = false
            field.delegate = self
            field.addTarget(self, action: #selector(editorChanged), for: .editingChanged)
            field.addTarget(self, action: #selector(editorEnded), for: .editingDidEnd)
            addSubview(field)
            for name in [UIAccessibility.voiceOverStatusDidChangeNotification, UIAccessibility.reduceMotionStatusDidChangeNotification,
                         UIAccessibility.darkerSystemColorsStatusDidChangeNotification, UIAccessibility.switchControlStatusDidChangeNotification] {
                NotificationCenter.default.addObserver(self, selector: #selector(refreshSettings), name: name, object: nil)
            }
        }
        settings()
        let link = CADisplayLink(target: self, selector: #selector(drawFrame))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }
    @objc private func refreshSettings() { settings() }
    func invalidate() { displayLink?.isPaused = false }
    override func layoutSubviews() {
        super.layoutSubviews()
        invalidate()
    }
    @objc private func drawFrame() {
        displayLink?.isPaused = true
        guard let screen = window?.windowScene?.screen, !bounds.isEmpty else { return }
        let scale = screen.scale
        layer.contentsScale = scale
        maui_apple_frame(Unmanaged.passUnretained(layer).toOpaque(),
                         Int32((bounds.width * scale).rounded()), Int32((bounds.height * scale).rounded()), Float(scale))
        if let state = Host.poll() { update(state) }
    }

    private func send(_ presses: Set<UIPress>, down: Bool) -> Set<UIPress> {
        var remaining = presses
        for press in presses {
            let key: Int32
            switch press.type {
            case .leftArrow: key = 0
            case .rightArrow: key = 1
            case .upArrow: key = 2
            case .downArrow: key = 3
            case .select: key = 4
            case .playPause: key = 5
            default: continue // Leave Menu/Home to the OS.
            }
            maui_apple_press(key, down)
            remaining.remove(press)
            invalidate()
        }
        return remaining
    }
    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let rest = send(presses, down: true)
        if !rest.isEmpty { super.pressesBegan(rest, with: event) }
    }
    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let rest = send(presses, down: false)
        if !rest.isEmpty { super.pressesEnded(rest, with: event) }
    }
    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let rest = send(presses, down: false)
        if !rest.isEmpty { super.pressesCancelled(rest, with: event) }
    }
}

private final class TVController: UIViewController {
    override func loadView() { view = TVSurface() }
}

@objc(MAUITVSceneDelegate)
private final class TVSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
               options connectionOptions: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = TVController()
        self.window = window
        window.makeKeyAndVisible()
        for url in connectionOptions.urlContexts { Host.send(["type":"url","url":url.url.absoluteString]) }
    }
    func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
        for url in contexts { Host.send(["type":"url","url":url.url.absoluteString]) }

    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        maui_apple_activity(1)
        TVSurface.current?.invalidate()
    }

    func sceneWillEnterForeground(_ scene: UIScene) { maui_apple_activity(4) }
    func sceneDidEnterBackground(_ scene: UIScene) { maui_apple_activity(5) }
    func sceneWillResignActive(_ scene: UIScene) { maui_apple_activity(0) }

    func sceneDidDisconnect(_ scene: UIScene) {
        window?.rootViewController = nil
        window = nil
        maui_apple_activity(2)
    }
}

private final class TVDelegate: UIResponder, UIApplicationDelegate {
    func applicationDidReceiveMemoryWarning(_ app: UIApplication) { maui_apple_activity(6) }
    func applicationWillTerminate(_ app: UIApplication) { maui_apple_activity(3) }
}

@MainActor @_cdecl("maui_apple_run")
public func runApplication() {
    _ = UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(TVDelegate.self))
}

@MainActor @_cdecl("maui_apple_invalidate")
public func invalidateFrame() { TVSurface.current?.invalidate() }
