import BackgroundTasks
import BeaconKit
import Security
import SwiftUI
import UserNotifications
import WidgetKit

let refreshTask = "dev.jirathip.beacon.refresh"

@main
struct BeaconApp: App {
    @State private var model = Model()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Root(model: model)
                .task { _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) }
        }
        .onChange(of: phase) { if phase == .background { scheduleRefresh() } }
        .backgroundTask(.appRefresh(refreshTask)) {
            scheduleRefresh()
            await model.refresh(background: true)
        }
    }
}

/// As often as iOS allows: the earliest date is now (ADR D8).
func scheduleRefresh() {
    try? BGTaskScheduler.shared.submit(BGAppRefreshTaskRequest(identifier: refreshTask))
}

@MainActor @Observable final class Model {
    private(set) var source = savedSource()
    private(set) var snapshot = StatusSnapshot.load()
    /// The monitor count while the first check after a config change is out.
    private(set) var checking: Int?
    private(set) var config: MonitorsConfig?
    /// The hub's last `GET /signals` body with its ETag and when it was last confirmed; only fetched in the foreground.
    private(set) var signals: (body: SignalsBody, etag: String?, at: Int)?
    private(set) var signalsNote: HostDetail.Note?
    let store = ConfigStore()
    private let refresher = Refresher()
    private var inFlight: Task<Void, Never>?

    /// Makes `source` current once its config has loaded; the caller shows a thrown error as "refused".
    func use(_ source: URL, loaded: LoadedConfig) {
        self.source = source
        UserDefaults.standard.set(ConfigSource.data(source), forKey: "source")
        snapshot = nil
        checking = loaded.config.monitors.count
        Task {
            await inFlight?.value
            await refresh()
        }
    }

    func monitor(of row: MonitorResult) -> Monitor? {
        config?.monitors.first { $0.name == row.name && $0.group == row.group }
    }

    /// The serve host a list row reads: a job row's, else a heartbeat whose host is in `hosts`.
    func host(of row: MonitorResult) -> String? {
        if let host = row.host { return host }
        guard case .heartbeat(let m) = monitor(of: row), config?.hosts?[m.host] != nil else { return nil }
        return m.host
    }

    /// A heartbeat's history on its own host; an http or tcp monitor's on the `prober`, if any (ADR H1).
    func history(of row: MonitorResult) -> HistoryTarget? {
        switch monitor(of: row) {
        case .heartbeat(let m): HistoryTarget(title: m.id, sub: "check on \(m.host)", host: m.host, check: m.id)
        case .http(let m) where config?.prober != nil:
            HistoryTarget(title: m.name, sub: "\(m.group.lowercased()) · http", host: config?.prober)
        case .tcp(let m) where config?.prober != nil:
            HistoryTarget(title: m.name, sub: "\(m.group.lowercased()) · tcp", host: config?.prober)
        default: nil
        }
    }

    /// The count of new signals; nil until the hub has answered, or while it does not.
    var newSignals: Int? { signalsNote == nil ? signals?.body.signals(.new).count : nil }

    func fetchSignals() async {
        guard let hub = config?.hub else { (signals, signalsNote) = (nil, nil); return }
        let now = Int(Date.now.timeIntervalSince1970)
        switch await HostMetrics().fetch(hub.host.signalsURL, etag: signals?.etag, timeout: hub.host.timeout_s ?? 5,
                                         decode: SignalsBody.decode) {
        case .fresh(let body, let etag): (signals, signalsNote) = ((body, etag, now), nil)
        case .unchanged: signals?.at = now; signalsNote = nil
        case .notServed: (signals, signalsNote) = (nil, .notServed)
        case .unreachable(let why): signalsNote = .unreachable(why)
        }
    }

    func refresh(background: Bool = false) async {
        if let inFlight { return await inFlight.value }
        let task = Task { await run(background: background) }
        inFlight = task
        await task.value
        inFlight = nil
    }

    private func run(background: Bool) async {
        guard let source else { return }
        let previous = snapshot?.rows ?? []
        let online = await networkAvailable()
        let next: StatusSnapshot
        do {
            let loaded = try await store.load(source)
            config = loaded.config
            let rows = await refresher.run(
                loaded.config, previous: previous, online: online, timeoutCap: background ? 10 : nil)
            next = StatusSnapshot(rows: rows, at: .now, configAt: loaded.at, configFailure: loaded.failure)
        } catch {
            let row = MonitorResult(
                name: "config", group: "config", state: online ? .down : .unknown, detail: describe(error), since: nil)
            next = StatusSnapshot(rows: [row], at: .now, configAt: .now, configFailure: nil)
        }
        try? next.save()
        snapshot = next
        checking = nil
        WidgetCenter.shared.reloadAllTimelines()
        guard background else { return await fetchSignals() }
        for alert in alerts(from: previous, to: next.rows) {
            let content = UNMutableNotificationContent()
            (content.title, content.body) = (alert.title, alert.body)
            try? await UNUserNotificationCenter.current()
                .add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }
}

/// The saved config URL; an older build's header or `.local` source is dropped, and its Keychain header with it.
func savedSource() -> URL? {
    let header: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "dev.jirathip.beacon", kSecAttrAccount: "config-header"]
    SecItemDelete(header as CFDictionary)
    guard let url = UserDefaults.standard.data(forKey: "source").flatMap(ConfigSource.url(from:)) else {
        UserDefaults.standard.removeObject(forKey: "source")
        return nil
    }
    return url
}
