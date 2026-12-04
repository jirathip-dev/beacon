import BeaconKit
import SwiftUI

/// The config-source controls: one https URL and [connect]. The start page and cfg use the same block (q1895).
struct SourceForm: View {
    let model: Model
    var current = false
    var done: () -> Void = {}
    @State private var url = "https://jirathips-mac-mini.tail8c3301.ts.net/config"
    @State private var error: String?
    @State private var connecting = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Field(label: "config url", value: $url, placeholder: "https://…/config", dim: connecting)
            HStack(spacing: 8) {
                Key(title: "connect", enabled: !url.isEmpty && !connecting) { Task { await connect() } }
                if connecting {
                    Text("↻ connecting · reaching the Mini").font(T.font(11)).foregroundStyle(T.mute)
                        .lineLimit(1).truncationMode(.middle)
                }
            }
            if let error {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Dot(color: T.red).alignmentGuide(.firstTextBaseline) { $0[.bottom] }
                    Text("refused").foregroundStyle(T.red)
                    Text(error).foregroundStyle(T.mute).lineLimit(2)
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(T.card)
                .overlay(alignment: .leading) { T.red.frame(width: 3) }
                .clipShape(RoundedRectangle(cornerRadius: T.radius))
            }
            if current, let source = model.source { sourceCard(source) }
            Spacer()
        }
        .font(T.font())
        .padding(16)
        .onAppear { if let source = model.source { url = source.absoluteString } }
    }

    func sourceCard(_ source: URL) -> some View {
        let failure = model.snapshot?.configFailure
        return Card(rule: T.accent) {
            row("source") { Text(source.host() ?? "--").foregroundStyle(T.fg).lineLimit(1).truncationMode(.middle) }
            T.line.frame(height: 1).padding(.leading, 12)
            row("fetched") { Text(model.snapshot.map { T.stamp($0.configAt) } ?? "--").foregroundStyle(T.fg) }
            T.line.frame(height: 1).padding(.leading, 12)
            row("last error") {
                Text(failure ?? "none").foregroundStyle(failure == nil ? T.mute : T.red)
                    .lineLimit(2).multilineTextAlignment(.trailing)
            }
            Spacer().frame(height: 2)
        }
    }

    func row(_ label: String, @ViewBuilder value: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(label).foregroundStyle(T.mute).fixedSize()
            Spacer(minLength: 0)
            value().font(T.font(11))
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
    }

    func connect() async {
        guard let u = URL(string: url.trimmingCharacters(in: .whitespacesAndNewlines)), u.scheme == "https" else {
            return error = "config url must be https"
        }
        (connecting, error) = (true, nil)
        defer { connecting = false }
        do {
            model.use(u, loaded: try await model.store.load(u))
            done()
        } catch {
            self.error = describe(error)
        }
    }
}
