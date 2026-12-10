// Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
// checks them against a Darl schema, and returns them with defaults filled
// in, as dictionaries or as your own Decodable types. It calls the darl C
// library, which the linker and loader must find.

import CDarl
import Foundation

/// Loads and checks configurations through the darl C library.
public enum Darl {
    /// What a load asks for beyond the configuration itself. Without
    /// `schema` or `schemaText`, the configuration's `#:schema` line or its
    /// own types are the schema.
    public struct Options {
        /// The schema file to check against, in place of the `#:schema` line.
        public var schema: String?
        /// A schema held as text to check against.
        public var schemaText: String?
        /// What diagnostics show for `schemaText`.
        public var schemaName: String?
        /// What diagnostics show for a configuration held as text.
        public var name: String?
        /// Fills `${NAME}` holes.
        public var bindings: [String: Binding]?
        /// Reads the environment variables the schema claims with `@env`
        /// and `env_prefix`.
        public var env: Bool
        /// Reads `${...}` in JSON, TOML, YAML, and KDL strings as holes.
        public var template: Bool
        /// Receives each warning of a load that succeeds.
        public var onWarning: ((Diagnostic) -> Void)?

        public init(
            schema: String? = nil,
            schemaText: String? = nil,
            schemaName: String? = nil,
            name: String? = nil,
            bindings: [String: Binding]? = nil,
            env: Bool = false,
            template: Bool = false,
            onWarning: ((Diagnostic) -> Void)? = nil
        ) {
            self.schema = schema
            self.schemaText = schemaText
            self.schemaName = schemaName
            self.name = name
            self.bindings = bindings
            self.env = env
            self.template = template
            self.onWarning = onWarning
        }
    }

    /// Loads the configuration file at `path`, in the format its extension
    /// names.
    public static func loadFile(_ path: String, _ options: Options = Options()) throws -> [String: Any] {
        try dictionary(request(Source(path: path), options))
    }

    /// Loads the configuration file at `path` and decodes it into `type`.
    public static func loadFile<T: Decodable>(
        _ path: String, as type: T.Type, _ options: Options = Options()
    ) throws -> T {
        try decode(type, request(Source(path: path), options))
    }

    /// Loads a configuration held as text, in `format`: "darl", "json",
    /// "toml", "yaml", or "kdl".
    public static func loadText(
        _ text: String, format: String, _ options: Options = Options()
    ) throws -> [String: Any] {
        try dictionary(request(Source(text: text, format: format, name: options.name), options))
    }

    /// Loads a configuration held as text and decodes it into `type`.
    public static func loadText<T: Decodable>(
        _ text: String, format: String, as type: T.Type, _ options: Options = Options()
    ) throws -> T {
        try decode(type, request(Source(text: text, format: format, name: options.name), options))
    }

    /// The darl library's version, such as "0.0.1".
    public static var version: String {
        String(cString: darl_version())
    }

    private struct Source: Encodable {
        var path: String?
        var text: String?
        var format: String?
        var name: String?
    }

    private struct Request: Encodable {
        var config: Source
        var schema: Source?
        var bindings: [String: Binding]?
        var env: Bool?
        var template: Bool?
    }

    private static func request(_ config: Source, _ options: Options) throws -> Any {
        var schema: Source?
        if let path = options.schema {
            schema = Source(path: path)
        } else if let text = options.schemaText {
            schema = Source(text: text, name: options.schemaName)
        }
        let body = Request(
            config: config,
            schema: schema,
            bindings: options.bindings,
            env: options.env ? true : nil,
            template: options.template ? true : nil
        )
        let requestJSON = String(decoding: try JSONEncoder().encode(body), as: UTF8.self)
        let parsed = try JSONSerialization.jsonObject(with: Data(call(requestJSON).utf8), options: .fragmentsAllowed)
        guard let result = parsed as? [String: Any] else {
            throw DarlError(message: "darl: the result is not an object", diagnostics: [])
        }
        guard result["ok"] as? Bool == true else {
            throw DarlError(
                message: result["error"] as? String ?? "",
                diagnostics: try decode([Diagnostic].self, result["diagnostics"] ?? [])
            )
        }
        if let onWarning = options.onWarning {
            try decode([Diagnostic].self, result["warnings"] ?? []).forEach(onWarning)
        }
        return result["value"] ?? NSNull()
    }

    private static func dictionary(_ value: Any) throws -> [String: Any] {
        guard let object = value as? [String: Any] else {
            throw DarlError(message: "darl: the configuration is not a table", diagnostics: [])
        }
        return object
    }

    private static func decode<T: Decodable>(_ type: T.Type, _ value: Any) throws -> T {
        let data = try JSONSerialization.data(withJSONObject: value, options: .fragmentsAllowed)
        return try JSONDecoder().decode(type, from: data)
    }

    /// Passes the JSON request to the C library and returns its result.
    private static func call(_ requestJSON: String) -> String {
        let result = requestJSON.withCString { darl_load($0) }
        defer { darl_free(result) }
        return String(cString: result!)
    }
}

/// A value for a `${NAME}` hole: a string, number, boolean, or null.
/// Literals convert, so `["PORT": 8080, "HOST": "example.com"]` works.
public enum Binding: Encodable, Sendable, Equatable,
    ExpressibleByStringLiteral, ExpressibleByIntegerLiteral, ExpressibleByFloatLiteral,
    ExpressibleByBooleanLiteral, ExpressibleByNilLiteral
{
    case string(String)
    case int(Int)
    case double(Double)
    case bool(Bool)
    case null

    public init(stringLiteral value: String) { self = .string(value) }
    public init(integerLiteral value: Int) { self = .int(value) }
    public init(floatLiteral value: Double) { self = .double(value) }
    public init(booleanLiteral value: Bool) { self = .bool(value) }
    public init(nilLiteral: ()) { self = .null }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .string(let value): try container.encode(value)
        case .int(let value): try container.encode(value)
        case .double(let value): try container.encode(value)
        case .bool(let value): try container.encode(value)
        case .null: try container.encodeNil()
        }
    }
}

/// One problem Darl found, pointing at the lines it is about.
public struct Diagnostic: Decodable, Sendable, Equatable {
    public let severity: String
    public let code: String
    public let name: String
    public let message: String
    public let notes: [String]
    public let labels: [Label]

    /// A place a diagnostic points at, with lines and columns counted
    /// from 1.
    public struct Label: Decodable, Sendable, Equatable {
        public let file: String
        public let line: Int
        public let column: Int
        public let endLine: Int
        public let endColumn: Int
        public let message: String?

        private enum CodingKeys: String, CodingKey {
            case file, line, column, message
            case endLine = "end_line"
            case endColumn = "end_column"
        }
    }
}

/// A configuration Darl refused, or a request it could not carry out. The
/// message is the diagnostics as text, as the darl command prints them.
public struct DarlError: Error, CustomStringConvertible, Sendable {
    public let message: String
    public let diagnostics: [Diagnostic]

    public var description: String { message }
}
