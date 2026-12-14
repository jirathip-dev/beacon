import Foundation

/// The config's `signals` block: the app reads only which host is the hub.
public struct SignalsConfig: Decodable, Sendable {
    public let hub: String
}

public enum SignalState: String, Sendable, CaseIterable {
    case new, routed, muted, resolved
}

extension SignalState: Decodable {
    /// A state this build does not know shows as new (ADR D1).
    public init(from decoder: any Decoder) throws {
        self = SignalState(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .new
    }
}

/// The hub's `GET /signals` body (signals-hub shapes.md); unknown fields are ignored.
public struct SignalsBody: Decodable, Sendable {
    public let version: Int
    public let hub: String
    public let signals: [Signal]

    public static func decode(_ data: Data) throws -> SignalsBody {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let body = try decoder.decode(SignalsBody.self, from: data)
        guard body.version == 1 else { throw BeaconError("unsupported version \(body.version)") }
        return body
    }

    /// The signals in one state, in the hub's order (newest `last_seen` first).
    public func signals(_ state: SignalState) -> [Signal] { signals.filter { $0.state == state } }
}

public struct Signal: Decodable, Sendable, Identifiable {
    public let id, source, title: String
    public let count: Int
    public let last_seen: Date
    public let state: SignalState
    /// The route's retry state while it keeps failing; a missing or malformed value is nil.
    public let failing: Failing?

    enum CodingKeys: String, CodingKey { case id, source, title, count, last_seen, state, failing }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        source = try c.decode(String.self, forKey: .source)
        title = try c.decode(String.self, forKey: .title)
        count = try c.decode(Int.self, forKey: .count)
        last_seen = try c.decode(Date.self, forKey: .last_seen)
        state = try c.decode(SignalState.self, forKey: .state)
        failing = try? c.decodeIfPresent(Failing.self, forKey: .failing)
    }
}

/// A route that keeps failing (shapes.md): all three fields, `tries` at least 1, or none of it.
public struct Failing: Decodable, Sendable, Equatable {
    public let tries: Int
    public let next_at: Date
    public let error: String

    /// The hub's retry limit: past it, it waits for the next occurrence.
    public static let retries = 3
    public var usedUp: Bool { tries > Self.retries }

    enum CodingKeys: String, CodingKey { case tries, next_at, error }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        tries = try c.decode(Int.self, forKey: .tries)
        next_at = try c.decode(Date.self, forKey: .next_at)
        error = try c.decode(String.self, forKey: .error)
        guard tries >= 1 else { throw BeaconError("failing.tries \(tries)") }
    }
}

/// The three moves a caller may ask the hub for (flow.md).
public enum Asked: String, Sendable {
    case mute, unmute, resolve

    var state: String {
        switch self {
        case .mute: "muted"
        case .unmute: "routed"
        case .resolve: "resolved"
        }
    }
}

extension MonitorsConfig {
    /// The `signals.hub` host, when the config names one that is in `hosts`.
    public var hub: (name: String, host: Host)? {
        guard let name = signals?.hub, let host = hosts?[name] else { return nil }
        return (name, host)
    }
}

extension Host {
    /// The status URL with `signals` as its last segment.
    public var signalsURL: URL { URL(string: "signals", relativeTo: url)?.absoluteURL ?? url }
    func signalURL(id: String) -> URL { URL(string: "signals/\(id)", relativeTo: url)?.absoluteURL ?? url }
}

private struct Refusal: Decodable { let error: String }

extension HostMetrics {
    /// `POST /signals/<id>` on the hub: nil once it took the move, else why not.
    public func ask(_ asked: Asked, signal id: String, on host: Host) async -> String? {
        var request = URLRequest(url: host.signalURL(id: id))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(#"{"state":"\#(asked.state)"}"#.utf8)
        let timeout = host.timeout_s ?? 5
        do {
            let (data, response, _) = try await transport.get(request, timeout: timeout)
            switch response.statusCode {
            case 200..<300: return nil
            case 404: return "no such signal"
            case let code: return (try? JSONDecoder().decode(Refusal.self, from: data))?.error ?? "HTTP \(code)"
            }
        } catch {
            return reason(error, timeout: timeout)
        }
    }
}
