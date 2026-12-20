import UIKit
import Metal
import QuartzCore

@MainActor private final class TVSurface: UIView {
    override class var layerClass: AnyClass { CAMetalLayer.self }
    override var canBecomeFocused: Bool { true }
    private var displayLink: CADisplayLink?
    static weak var current: TVSurface?

    override func didMoveToWindow() {
        displayLink?.invalidate()
        displayLink = nil
        guard window != nil else { return }
        Self.current = self
        let link = CADisplayLink(target: self, selector: #selector(drawFrame))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }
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
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        maui_apple_activity(1)
        TVSurface.current?.invalidate()
    }

    func sceneWillResignActive(_ scene: UIScene) { maui_apple_activity(0) }

    func sceneDidDisconnect(_ scene: UIScene) {
        window?.rootViewController = nil
        window = nil
        maui_apple_activity(2)
    }
}

private final class TVDelegate: UIResponder, UIApplicationDelegate {
    func applicationWillTerminate(_ app: UIApplication) { maui_apple_activity(3) }
}

@MainActor @_cdecl("maui_apple_run")
public func runApplication() {
    _ = UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(TVDelegate.self))
}

@MainActor @_cdecl("maui_apple_invalidate")
public func invalidateFrame() { TVSurface.current?.invalidate() }
