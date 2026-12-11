import Darl
import Foundation
import XCTest

final class DarlTests: XCTestCase {
    let schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

    struct Config: Decodable, Equatable {
        let port: Int
        let mode: String
    }

    func testLoadTextFillsDefaults() throws {
        let config = try Darl.loadText(#"{"port": 8080}"#, format: "json", .init(schemaText: schema))
        XCTAssertEqual(config["port"] as? Int, 8080)
        XCTAssertEqual(config["mode"] as? String, "safe")
    }

    func testLoadTextDecodesIntoAType() throws {
        let config = try Darl.loadText(
            #"{"port": 8080}"#, format: "json", as: Config.self, .init(schemaText: schema))
        XCTAssertEqual(config, Config(port: 8080, mode: "safe"))
    }

    func testLoadTextReportsAViolation() throws {
        XCTAssertThrowsError(try Darl.loadText("port = 70000\n", format: "toml", .init(schemaText: schema))) {
            guard let error = $0 as? DarlError else {
                return XCTFail("want DarlError, got \($0)")
            }
            XCTAssertEqual(error.diagnostics.first?.code, "DRL2001")
            XCTAssertEqual(error.diagnostics.first?.labels.first?.line, 1)
            XCTAssertTrue(error.message.contains("70000"))
        }
    }

    func testLoadFileFollowsTheSchemaLine() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try schema.write(to: dir.appendingPathComponent("app.schema.darl"), atomically: true, encoding: .utf8)
        let path = dir.appendingPathComponent("app.darl")
        try "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n"
            .write(to: path, atomically: true, encoding: .utf8)
        XCTAssertEqual(try Darl.loadFile(path.path, as: Config.self), Config(port: 443, mode: "fast"))
    }

    func testBindingsKeepTheirTypes() throws {
        let holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
        let config = try Darl.loadText(
            "{}", format: "json", .init(schemaText: holes, bindings: ["NAME": "8", "COUNT": 8]))
        XCTAssertEqual(config["name"] as? String, "8")
        XCTAssertEqual(config["count"] as? Int, 8)
    }

    func testVersionIsSet() {
        XCTAssertFalse(Darl.version.isEmpty)
    }
}
