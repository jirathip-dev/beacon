import BeaconKit
import SwiftUI

struct MonitorRow: View {
    let row: MonitorResult
    /// true: a mute `›` for a row that opens its host; false: the same width blank; nil: neither.
    var chevron: Bool? = nil
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                Dot(color: T.color(row.state))
                Text(row.name).foregroundStyle(T.fg).lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 8)
                HStack(spacing: 0) {
                    Text(row.state == .unknown ? "--" : row.state.rawValue).foregroundStyle(T.color(row.state))
                    if row.state != .unknown, let since = row.since {
                        Text(" since \(T.stamp(since))").foregroundStyle(T.mute)
                    }
                }
                .font(T.font(11)).fixedSize()
                if let chevron {
                    Text("›").foregroundStyle(T.mute).frame(width: 22, alignment: .trailing).opacity(chevron ? 1 : 0)
                }
            }
            if row.state == .down, !row.detail.isEmpty {
                Text(row.detail).font(T.font(11)).foregroundStyle(T.mute)
                    .lineLimit(1).truncationMode(.tail)
                    .padding(.leading, 15)
            }
        }
        .font(T.font())
        .padding(.horizontal, 12).padding(.vertical, 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .leading) { if row.state == .down { T.red.frame(width: 3) } }
    }
}
