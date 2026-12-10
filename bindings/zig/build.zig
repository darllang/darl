const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const library_dir = b.option([]const u8, "darl-lib-dir", "Directory holding libdarl, when the linker does not find it");

    // Zig 0.17 has no @cImport: the build translates the C header instead.
    const header = b.addTranslateC(.{
        .root_source_file = b.path("../c/darl.h"),
        .target = target,
        .optimize = optimize,
    });

    const darl = b.addModule("darl", .{
        .root_source_file = b.path("src/darl.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
        .imports = &.{.{ .name = "c", .module = header.createModule() }},
    });
    if (library_dir) |dir| {
        darl.addLibraryPath(.{ .cwd_relative = dir });
        darl.addRPath(.{ .cwd_relative = dir });
    }
    darl.linkSystemLibrary("darl", .{});

    const tests = b.addTest(.{ .root_module = darl });
    const run_tests = b.addRunArtifact(tests);
    b.step("test", "Run the darl tests").dependOn(&run_tests.step);
}
