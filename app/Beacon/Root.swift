import SwiftUI

struct Root: View {
    let model: Model
    @State private var settings = false
    @State private var nav = Nav()
    @Environment(\.scenePhase) private var phase

    var body: some View {
        if model.source == nil, model.snapshot == nil {
            start
        } else {
            Group {
                if let top = nav.open.last {
                    top.id(nav.open.count)
                } else {
                    MonitorList(model: model) { settings = true }
                }
            }
                .environment(nav)
                .task(id: phase) {
                    while phase == .active, !Task.isCancelled {
                        await model.refresh()
                        try? await Task.sleep(for: .seconds(60))
                    }
                }
                .sheet(isPresented: Binding { settings || model.source == nil } set: { settings = $0 }) {
                    Group {
                        if model.source == nil {
                            start.interactiveDismissDisabled()
                        } else {
                            VStack(spacing: 0) {
                                TopBar(title: "config", key: "done") { settings = false }
                                SourceForm(model: model, current: true) { settings = false }
                            }
                        }
                    }
                    .background(T.bg)
                    .presentationBackground(T.bg)
                }
        }
    }

    var start: some View {
        VStack(spacing: 0) {
            TopBar(title: "beacon")
            SourceForm(model: model)
        }
        .background(T.bg)
    }
}
