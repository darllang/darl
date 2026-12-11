defmodule DarlTest do
  use ExUnit.Case, async: true

  @schema "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

  test "load_text fills defaults" do
    assert {:ok, %{"port" => 8080, "mode" => "safe"}} ==
             Darl.load_text(~s({"port": 8080}), format: "json", schema_text: @schema)
  end

  test "load_text reports a violation" do
    assert {:error, %Darl.Error{} = error} =
             Darl.load_text("port = 70000\n", format: "toml", schema_text: @schema)

    [diagnostic | _] = error.diagnostics
    assert diagnostic.code == "DRL2001"
    assert hd(diagnostic.labels).line == 1
    assert Exception.message(error) =~ "70000"
  end

  test "load_file follows the schema line" do
    dir = Path.join(System.tmp_dir!(), "darl-#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    on_exit(fn -> File.rm_rf!(dir) end)
    File.write!(Path.join(dir, "app.schema.darl"), @schema)
    path = Path.join(dir, "app.darl")
    File.write!(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
    assert Darl.load_file!(path) == %{"port" => 443, "mode" => "fast"}
  end

  test "bindings keep their types" do
    holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"

    config =
      Darl.load_text!("{}",
        format: "json",
        schema_text: holes,
        bindings: %{"NAME" => "8", "COUNT" => 8}
      )

    assert config == %{"name" => "8", "count" => 8}
  end

  test "version is set" do
    assert Darl.version() != ""
  end
end
