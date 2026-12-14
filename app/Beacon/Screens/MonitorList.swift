import BeaconKit
import SwiftUI

struct MonitorList: View {
    let model: Model
    let openSettings: () -> Void
    @Environment(Nav.self) private var nav
    var body: some View {
        VStack(spacing: 0) {
            TopBar(title: "beacon", key: "cfg", action: openSettings, extra: model.config?.hub.map { hub in
                Key(title: "signals", count: model.newSignals) { nav.push(Signals(model: model, hub: hub.name)) }
            })
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let snapshot = model.snapshot {
                        if snapshot.rows.isEmpty {
                            StateCard(phrase: "dark coast", plain: "no monitors", key: ("change config", openSettings))
                        } else {
                            Summary(snapshot: snapshot)
                            ForEach(groups(snapshot.rows), id: \.0) {
                                GroupCard(name: $0.0, rows: $0.1, open: opens)
                            }
                        }
                    } else {
                        StateCard(glyph: "↻", phrase: "lighting up",
                                  plain: model.checking.map { "checking \($0) monitors" } ?? "loading config")
                    }
                }
                .screenBody(side: 12)
            }
            .refreshable { await model.refresh() }
        }
        .background(T.bg)
    }

    func opens(_ row: MonitorResult) -> (() -> Void)? {
        if let name = model.host(of: row) { return { nav.push(HostDetail(model: model, name: name)) } }
        return model.history(of: row).map { t in
            { nav.push(HistoryScreen(model: model, target: t, monitor: model.monitor(of: row))) }
        }
    }

    /// Groups in the config's order.
    func groups(_ rows: [MonitorResult]) -> [(String, [MonitorResult])] {
        rows.map(\.group).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
            .map { name in (name, rows.filter { $0.group == name }) }
    }
}
