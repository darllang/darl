//! Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
//! checks them against a Darl schema, and returns them as `std.json.Value`
//! trees or as a type of yours, with defaults filled in. It calls the darl
//! C library, linked as the system library `darl`, through
//! bindings the build translates from `darl.h`.
//!
//! ```zig
//! var diagnostics: darl.Diagnostics = .init(gpa);
//! defer diagnostics.deinit();
//! const config = try darl.loadFile(gpa, "app.toml", .{ .schema = "app.schema.darl", .diagnostics = &diagnostics });
//! defer config.deinit();
//! ```

const std = @import("std");
const Allocator = std.mem.Allocator;
const json = std.json;

const c = @import("c");

/// `error.Refused` means Darl refused the configuration or could not carry
/// out the request; `Options.diagnostics` then holds the reasons.
/// `error.UnexpectedResult` means the library answered with malformed JSON.
pub const Error = error{ Refused, UnexpectedResult } || Allocator.Error;

/// A span of a file that a diagnostic points at.
pub const Label = struct {
    file: ?[]const u8 = null,
    line: u32 = 0,
    column: u32 = 0,
    end_line: u32 = 0,
    end_column: u32 = 0,
    message: ?[]const u8 = null,
};

/// One finding, in the shape `darl check-config --format json` prints.
pub const Diagnostic = struct {
    severity: []const u8 = "",
    code: []const u8 = "",
    name: []const u8 = "",
    message: []const u8 = "",
    notes: []const []const u8 = &.{},
    labels: []const Label = &.{},
};

/// What a load reports beside its value: on `error.Refused`, the message
/// as the darl command prints it and every diagnostic; on success, the
/// warnings. Each load replaces the fields; the arena owns their memory.
pub const Diagnostics = struct {
    arena: std.heap.ArenaAllocator,
    message: []const u8 = "",
    errors: []const Diagnostic = &.{},
    warnings: []const Diagnostic = &.{},

    pub fn init(gpa: Allocator) Diagnostics {
        return .{ .arena = .init(gpa) };
    }

    pub fn deinit(self: *Diagnostics) void {
        self.arena.deinit();
        self.* = undefined;
    }
};

/// The request fields every load shares.
pub const Options = struct {
    /// Path of the schema. Without `schema` or `schema_text`, the
    /// configuration's `#:schema` line or its own types are the schema.
    schema: ?[]const u8 = null,
    schema_text: ?[]const u8 = null,
    /// What diagnostics show for `schema_text`.
    schema_name: ?[]const u8 = null,
    /// A JSON object of hole names to strings, numbers, booleans, or null.
    bindings: ?json.Value = null,
    /// Read the environment variables the schema claims.
    env: bool = false,
    /// Read `${...}` in JSON, TOML, YAML, and KDL strings as holes.
    template: bool = false,
    /// Filled with the reasons for a refusal, or with the warnings.
    diagnostics: ?*Diagnostics = null,
};

/// How to read a configuration held as text.
pub const TextOptions = struct {
    /// "darl", "json", "toml", "yaml", or "kdl"; by default, the one the
    /// name's extension names, else Darl.
    format: ?[]const u8 = null,
    /// What diagnostics show for the text.
    name: ?[]const u8 = null,
};

const Config = struct {
    path: ?[]const u8 = null,
    text: ?[]const u8 = null,
    format: ?[]const u8 = null,
    name: ?[]const u8 = null,
};

const Schema = struct {
    path: ?[]const u8 = null,
    text: ?[]const u8 = null,
    name: ?[]const u8 = null,
};

const Request = struct {
    config: Config,
    schema: ?Schema,
    bindings: ?json.Value,
    env: ?bool,
    template: ?bool,
};

const Refusal = struct {
    @"error": []const u8,
    diagnostics: []const Diagnostic,
};

const Warnings = struct {
    warnings: []const Diagnostic,
};

/// Loads the configuration file at `path`, in the format its extension
/// names. Call `deinit` on the result.
pub fn loadFile(gpa: Allocator, path: []const u8, options: Options) Error!json.Parsed(json.Value) {
    return request(gpa, .{ .path = path }, options);
}

/// Loads a configuration held as text. Call `deinit` on the result.
pub fn loadText(gpa: Allocator, text: []const u8, text_options: TextOptions, options: Options) Error!json.Parsed(json.Value) {
    return request(gpa, .{ .text = text, .format = text_options.format, .name = text_options.name }, options);
}

/// Loads the configuration file at `path` into a `T`, as
/// `std.json.parseFromValue` reads it. Call `deinit` on the result.
pub fn loadFileAs(comptime T: type, gpa: Allocator, path: []const u8, options: Options) (Error || json.ParseFromValueError)!json.Parsed(T) {
    const tree = try loadFile(gpa, path, options);
    defer tree.deinit();
    return json.parseFromValue(T, gpa, tree.value, .{ .ignore_unknown_fields = true });
}

/// Loads a configuration held as text into a `T`. Call `deinit` on the
/// result.
pub fn loadTextAs(comptime T: type, gpa: Allocator, text: []const u8, text_options: TextOptions, options: Options) (Error || json.ParseFromValueError)!json.Parsed(T) {
    const tree = try loadText(gpa, text, text_options, options);
    defer tree.deinit();
    return json.parseFromValue(T, gpa, tree.value, .{ .ignore_unknown_fields = true });
}

/// The darl library's version, such as "0.1.0".
pub fn version() []const u8 {
    return std.mem.span(c.darl_version());
}

fn schemaSource(options: Options) ?Schema {
    if (options.schema) |path| return .{ .path = path };
    if (options.schema_text) |text| return .{ .text = text, .name = options.schema_name };
    return null;
}

fn request(gpa: Allocator, config: Config, options: Options) Error!json.Parsed(json.Value) {
    const body: Request = .{
        .config = config,
        .schema = schemaSource(options),
        .bindings = options.bindings,
        .env = if (options.env) true else null,
        .template = if (options.template) true else null,
    };
    var out: std.Io.Writer.Allocating = .init(gpa);
    defer out.deinit();
    json.Stringify.value(body, .{ .emit_null_optional_fields = false }, &out.writer) catch return error.OutOfMemory;
    out.writer.writeByte(0) catch return error.OutOfMemory;
    const written = out.written();

    const raw = c.darl_load(written[0 .. written.len - 1 :0].ptr);
    defer c.darl_free(raw);
    const result = std.mem.span(raw);

    var parsed = json.parseFromSlice(json.Value, gpa, result, .{ .allocate = .alloc_always }) catch |err| switch (err) {
        error.OutOfMemory => return error.OutOfMemory,
        else => return error.UnexpectedResult,
    };
    errdefer parsed.deinit();
    if (parsed.value != .object) return error.UnexpectedResult;
    const reply = parsed.value.object;

    const ok = reply.get("ok") orelse return error.UnexpectedResult;
    if (ok != .bool) return error.UnexpectedResult;
    if (!ok.bool) {
        if (options.diagnostics) |diagnostics| {
            const refusal = try readReport(Refusal, diagnostics, result);
            diagnostics.message = refusal.@"error";
            diagnostics.errors = refusal.diagnostics;
            diagnostics.warnings = &.{};
        }
        return error.Refused;
    }
    if (options.diagnostics) |diagnostics| {
        diagnostics.message = "";
        diagnostics.errors = &.{};
        diagnostics.warnings = (try readReport(Warnings, diagnostics, result)).warnings;
    }
    parsed.value = reply.get("value") orelse return error.UnexpectedResult;
    return parsed;
}

/// Reads the report part of a result into the diagnostics' arena.
fn readReport(comptime T: type, diagnostics: *Diagnostics, result: []const u8) Error!T {
    return json.parseFromSliceLeaky(T, diagnostics.arena.allocator(), result, .{
        .ignore_unknown_fields = true,
        .allocate = .alloc_always,
    }) catch |err| switch (err) {
        error.OutOfMemory => return error.OutOfMemory,
        else => return error.UnexpectedResult,
    };
}

const testing = std.testing;

const test_schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

const AppConfig = struct {
    port: i64,
    mode: []const u8,
};

test "loadText fills defaults" {
    const config = try loadTextAs(AppConfig, testing.allocator, "{\"port\": 8080}", .{ .format = "json" }, .{ .schema_text = test_schema });
    defer config.deinit();
    try testing.expectEqual(@as(i64, 8080), config.value.port);
    try testing.expectEqualStrings("safe", config.value.mode);
}

test "loadText reports a violation" {
    var diagnostics: Diagnostics = .init(testing.allocator);
    defer diagnostics.deinit();
    const result = loadText(testing.allocator, "port = 70000\n", .{ .format = "toml" }, .{
        .schema_text = test_schema,
        .diagnostics = &diagnostics,
    });
    try testing.expectError(error.Refused, result);
    const diagnostic = diagnostics.errors[0];
    try testing.expectEqualStrings("DRL2001", diagnostic.code);
    try testing.expectEqual(@as(u32, 1), diagnostic.labels[0].line);
    try testing.expect(std.mem.indexOf(u8, diagnostics.message, "70000") != null);
}

test "loadFile follows the schema line" {
    var dir = testing.tmpDir(.{});
    defer dir.cleanup();
    const io = testing.io;
    try dir.dir.writeFile(io, .{ .sub_path = "app.schema.darl", .data = test_schema });
    try dir.dir.writeFile(io, .{ .sub_path = "app.darl", .data = "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n" });
    const path = try dir.dir.realPathFileAlloc(io, "app.darl", testing.allocator);
    defer testing.allocator.free(path);

    const config = try loadFile(testing.allocator, path, .{});
    defer config.deinit();
    try testing.expectEqual(@as(i64, 443), config.value.object.get("port").?.integer);
    try testing.expectEqualStrings("fast", config.value.object.get("mode").?.string);
}

test "bindings keep their types" {
    var holes: json.ObjectMap = .empty;
    defer holes.deinit(testing.allocator);
    try holes.put(testing.allocator, "NAME", .{ .string = "8" });
    try holes.put(testing.allocator, "COUNT", .{ .integer = 8 });

    const config = try loadText(testing.allocator, "{}", .{ .format = "json" }, .{
        .schema_text = "name: String = ${NAME}\ncount: Int = ${COUNT}\n",
        .bindings = .{ .object = holes },
    });
    defer config.deinit();
    try testing.expectEqualStrings("8", config.value.object.get("name").?.string);
    try testing.expectEqual(@as(i64, 8), config.value.object.get("count").?.integer);
}

test "version is set" {
    try testing.expect(version().len > 0);
}
