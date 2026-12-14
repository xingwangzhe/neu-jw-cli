import AppKit
import Foundation
import WebKit

private let schoolHost = "jwxt.neu.edu.cn"
private let portal = URL(string: "https://jwxt.neu.edu.cn/jwapp/sys/homeapp/home/index.html?av=&contextPath=/jwapp#/")!

private struct SessionCookie: Encodable {
    let name: String
    let value: String
    let domain: String
    let path: String
    let expires: TimeInterval

    init?(_ cookie: HTTPCookie) {
        let domain = cookie.domain.hasPrefix(".") ? String(cookie.domain.dropFirst()) : cookie.domain
        guard domain == schoolHost else { return nil }
        self.name = cookie.name
        self.value = cookie.value
        self.domain = domain
        self.path = cookie.path
        self.expires = cookie.expiresDate?.timeIntervalSince1970 ?? -1
    }
}

@MainActor
private final class LoginWindow: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate {
    private let store = WKWebsiteDataStore.nonPersistent()
    private var window: NSWindow?
    private var webView: WKWebView?
    private var timer: Timer?
    private let deadline = Date().addingTimeInterval(300)
    private var checking = false
    private(set) var succeeded = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = store
        let view = WKWebView(frame: .zero, configuration: config)
        view.navigationDelegate = self
        view.uiDelegate = self
        let frame = NSRect(x: 0, y: 0, width: 1000, height: 750)
        let window = NSWindow(contentRect: frame, styleMask: [.titled, .closable, .resizable, .miniaturizable],
                              backing: .buffered, defer: false)
        window.title = "东北大学教务 · 专用登录"
        window.delegate = self
        window.contentView = view
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApplication.shared.activate(ignoringOtherApps: true)
        self.window = window
        webView = view
        view.load(URLRequest(url: portal))
        timer = Timer.scheduledTimer(timeInterval: 0.65, target: self,
                                     selector: #selector(checkLogin), userInfo: nil, repeats: true)
    }

    private func isSchool(_ url: URL?) -> Bool {
        url?.scheme == "https" && url?.host == schoolHost && (url?.port == nil || url?.port == 443)
    }

    @objc private func checkLogin() {
        if Date() >= deadline {
            NSApplication.shared.terminate(nil)
            return
        }
        guard !checking, let view = webView, isSchool(view.url) else { return }
        checking = true
        view.evaluateJavaScript("Boolean(document.body && document.body.innerText.includes('我的应用'))") {
            [weak self] result, _ in
            guard let self else { return }
            guard result as? Bool == true, self.isSchool(view.url) else {
                self.checking = false
                return
            }
            self.store.httpCookieStore.getAllCookies { [weak self] entries in
                guard let self else { return }
                defer { self.checking = false }
                guard self.isSchool(view.url) else { return }
                let schoolCookies = entries.compactMap(SessionCookie.init)
                guard !schoolCookies.isEmpty,
                      let data = try? JSONEncoder().encode(schoolCookies), data.count <= 65_536 else { return }
                do {
                    try FileHandle.standardOutput.write(contentsOf: data)
                    self.succeeded = true
                } catch { /* No credential values in error output. */ }
                NSApplication.shared.terminate(nil)
            }
        }
    }

    func windowWillClose(_ notification: Notification) {
        NSApplication.shared.terminate(nil)
    }

    func applicationWillTerminate(_ notification: Notification) {
        timer?.invalidate()
        // When called by the enclosing CLI, exit status is part of its protocol.
        if !succeeded { exit(1) }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(action.request.url?.scheme == "https" ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if action.targetFrame == nil && action.request.url?.scheme == "https" {
            webView.load(action.request)
        }
        return nil
    }
}

@main
enum NeuJwWebKit {
    @MainActor static func main() {
        if CommandLine.arguments.dropFirst().first == "--self-test" {
            let base: [HTTPCookiePropertyKey: Any] = [.name: "DEMO", .value: "fixture",
                                                     .domain: schoolHost, .path: "/"]
            let outside = base.merging([.domain: ".neu.edu.cn"]) { _, new in new }
            let accepted = HTTPCookie(properties: base).flatMap(SessionCookie.init)
            let rejected = HTTPCookie(properties: outside).flatMap(SessionCookie.init)
            guard accepted?.domain == schoolHost, rejected == nil else { exit(1) }
            return
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        let delegate = LoginWindow()
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }
}
