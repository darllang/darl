using System.Collections.Generic;
using System.IO;
using Xunit;

namespace DarlLang.Tests;

public sealed class DarlTests
{
    private const string Schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

    private sealed record Config(int Port, string Mode);

    [Fact]
    public void LoadTextFillsDefaults()
    {
        var config = Darl.LoadText("""{"port": 8080}""", "json", new DarlOptions { SchemaText = Schema });
        Assert.Equal(8080, (int)config["port"]!);
        Assert.Equal("safe", (string)config["mode"]!);
    }

    [Fact]
    public void LoadTextDecodesIntoAType()
    {
        var config = Darl.LoadText<Config>("""{"port": 8080}""", "json", new DarlOptions { SchemaText = Schema });
        Assert.Equal(new Config(8080, "safe"), config);
    }

    [Fact]
    public void LoadTextReportsAViolation()
    {
        var error = Assert.Throws<DarlException>(
            () => Darl.LoadText("port = 70000\n", "toml", new DarlOptions { SchemaText = Schema }));
        Assert.Equal("DRL2001", error.Diagnostics[0].Code);
        Assert.Equal(1, error.Diagnostics[0].Labels[0].Line);
        Assert.Contains("70000", error.Message);
    }

    [Fact]
    public void LoadFileFollowsTheSchemaLine()
    {
        var dir = Directory.CreateTempSubdirectory("darl-");
        try
        {
            File.WriteAllText(Path.Combine(dir.FullName, "app.schema.darl"), Schema);
            var path = Path.Combine(dir.FullName, "app.darl");
            File.WriteAllText(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n");
            Assert.Equal(new Config(443, "fast"), Darl.LoadFile<Config>(path));
        }
        finally
        {
            dir.Delete(recursive: true);
        }
    }

    [Fact]
    public void BindingsKeepTheirTypes()
    {
        var options = new DarlOptions
        {
            SchemaText = "name: String = ${NAME}\ncount: Int = ${COUNT}\n",
            Bindings = new Dictionary<string, object?> { ["NAME"] = "8", ["COUNT"] = 8 },
        };
        var config = Darl.LoadText("{}", "json", options);
        Assert.Equal("8", (string)config["name"]!);
        Assert.Equal(8, (int)config["count"]!);
    }

    [Fact]
    public void VersionIsSet()
    {
        Assert.NotEmpty(Darl.Version);
    }
}
