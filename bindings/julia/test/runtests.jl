using Darl
using Test

const SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

@testset "Darl" begin
    @testset "load_text fills defaults" begin
        config = Darl.load_text("{\"port\": 8080}"; format = "json", schema_text = SCHEMA)
        @test config == Dict("port" => 8080, "mode" => "safe")
    end

    @testset "load_text reports a violation" begin
        error = try
            Darl.load_text("port = 70000\n"; format = "toml", schema_text = SCHEMA)
            nothing
        catch caught
            caught
        end
        @test error isa DarlError
        diagnostic = first(error.diagnostics)
        @test diagnostic.code == "DRL2001"
        @test first(diagnostic.labels).line == 1
        @test occursin("70000", error.message)
    end

    @testset "load_file follows the schema line" begin
        mktempdir() do dir
            write(joinpath(dir, "app.schema.darl"), SCHEMA)
            path = joinpath(dir, "app.darl")
            write(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
            @test Darl.load_file(path) == Dict("port" => 443, "mode" => "fast")
        end
    end

    @testset "bindings keep their types" begin
        holes = "name: String = \${NAME}\ncount: Int = \${COUNT}\n"
        config = Darl.load_text(
            "{}";
            format = "json",
            schema_text = holes,
            bindings = Dict("NAME" => "8", "COUNT" => 8),
        )
        @test config == Dict("name" => "8", "count" => 8)
        @test config["count"] isa Integer
    end

    @testset "version is set" begin
        @test !isempty(Darl.version())
    end
end
