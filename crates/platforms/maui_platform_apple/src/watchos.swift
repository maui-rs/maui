import SwiftUI

// SwiftUI owns only the system surface. All view state, layout, hit testing
// and painting are supplied by the MAUI application.
@MainActor private final class Frames: ObservableObject {
    static let shared = Frames()
    @Published var revision: UInt = 0
    fileprivate var dragging = false
    @Published var crown = 0.0
    @Published var nodes = [SemanticPeer]()
    @Published var editing = false
    @Published var text = ""
    var secure = false
    var action = "Done"
    var closingSession: Int?
    var session = -1
    func update(_ state: HostState) {
        if let nodes = state.semantics { self.nodes = nodes }
        if let edit = state.editor {
            if session != state.session {
                session = state.session
                text = edit.text
                secure = state.password
                action = state.action
                editing = true
            }
        } else if editing { editing = false }
    }
    private var pending = false

    func schedule() {
        guard !pending else { return }
        pending = true
        DispatchQueue.main.async { [self] in
            pending = false
            revision &+= 1
        }
    }
}

private struct WatchSurface: View {
    @ObservedObject private var frames = Frames.shared
    @Environment(\.displayScale) private var scale
    @Environment(\.scenePhase) private var phase

    @Environment(\.colorScheme) private var scheme
    @Environment(\.layoutDirection) private var direction
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.locale) private var locale
    @ScaledMetric private var textScale: CGFloat = 1

    var body: some View {
        let revision = frames.revision
        Canvas(opaque: false, rendersAsynchronously: false) { context, size in
            _ = revision
            guard Thread.isMainThread, size.width > 0, size.height > 0 else { return }
            context.withCGContext { cg in
                maui_apple_frame(Unmanaged.passUnretained(cg).toOpaque(),
                    Int32((size.width * scale).rounded()), Int32((size.height * scale).rounded()), Float(scale))
                if let state = Host.poll() {
                    DispatchQueue.main.async { frames.update(state) }
                }
            }
        }
        .accessibilityChildren {
            ForEach(frames.nodes) { node in
                if node.adjustable {
                    Text(node.label).accessibilityValue(node.value).accessibilityHint(node.description)
                        .accessibilityAdjustableAction { direction in
                            Host.send(["type":"semantics", "id":node.id,
                                       "action":direction == .increment ? "increment" : "decrement"])
                        }.disabled(node.disabled)
                } else if node.click || node.focus {
                    Button(action: { Host.send(["type":"semantics","id":node.id]) }) {
                        Text(node.label + " " + node.value)
                    }.disabled(node.disabled)
                        .accessibilityHint(node.description)
                        .accessibilityAddTraits(node.selected == true || node.checked == true ? .isSelected : [])
                } else {
                    Text(node.label + " " + node.value).accessibilityHint(node.description)
                }
            }
        }
        .onChange(of: [scheme == .dark, direction == .rightToLeft, reduce, contrast == .increased, voiceOver].description + String(Double(textScale)) + locale.identifier, initial: true) { _, _ in
            Host.settings(dark: scheme == .dark, scale: textScale, rtl: direction == .rightToLeft,
                          reduce: reduce, contrast: contrast == .increased, reader: voiceOver)
            // SwiftUI places this canvas inside its safe area.
        }
        .onOpenURL { url in Host.send(["type":"url","url":url.absoluteString]) }
        .sheet(isPresented: $frames.editing, onDismiss: {
            let closed = frames.closingSession ?? frames.session
            frames.closingSession = nil
            Host.send(["type":"dismiss","session":closed])
            if frames.session == closed {
                frames.session = -1
                frames.text = ""
            }
        }) {
            VStack {
                if frames.secure { SecureField("", text: $frames.text) }
                else { TextField("", text: $frames.text) }
                Button(frames.action == "Unspecified" ? "Done" : frames.action) {
                    frames.closingSession = frames.session
                    Host.edit(frames.text, session: frames.session, confirm: true)
                    frames.editing = false
                }
            }
        }
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { value in
            maui_apple_touch(frames.dragging ? 2 : 0, Float(value.location.x * scale), Float(value.location.y * scale))
            frames.dragging = true
            frames.schedule()
        }.onEnded { value in
            maui_apple_touch(1, Float(value.location.x * scale), Float(value.location.y * scale))
            frames.dragging = false
            frames.schedule()
        })
        .focusable(true)
        .digitalCrownRotation($frames.crown, from: -1000000, through: 1000000, by: 1,
                              sensitivity: .medium, isContinuous: false, isHapticFeedbackEnabled: true)
        .onChange(of: frames.crown) { previous, current in
            maui_apple_crown(Float(previous - current) * 12)
            frames.schedule()
        }
        .onChange(of: phase, initial: true) { _, next in
            if next != .active && frames.dragging {
                maui_apple_touch(3, 0, 0)
                frames.dragging = false
            }
            if next == .background {
                maui_apple_activity(5)
            } else {
                maui_apple_activity(4)
                maui_apple_activity(next == .active ? 1 : 0)
            }
            if next == .active { frames.schedule() }
        }
    }
}

private struct WatchApplication: App {
    var body: some Scene { WindowGroup { WatchSurface() } }
}

@MainActor @_cdecl("maui_apple_run")
public func runApplication() { WatchApplication.main() }

@MainActor @_cdecl("maui_apple_invalidate")
public func invalidateFrame() { Frames.shared.schedule() }
