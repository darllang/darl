# frozen_string_literal: true

require "minitest/autorun"
require "tmpdir"
require_relative "../lib/darl"

class TestDarl < Minitest::Test
  SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

  def test_load_text_fills_defaults
    config = Darl.load_text('{"port": 8080}', format: "json", schema_text: SCHEMA)
    assert_equal({ "port" => 8080, "mode" => "safe" }, config)
  end

  def test_load_text_reports_a_violation
    error = assert_raises(Darl::Error) do
      Darl.load_text("port = 70000\n", format: "toml", schema_text: SCHEMA)
    end
    diagnostic = error.diagnostics.first
    assert_equal "DRL2001", diagnostic["code"]
    assert_equal 1, diagnostic["labels"].first["line"]
    assert_includes error.message, "70000"
  end

  def test_load_file_follows_the_schema_line
    Dir.mktmpdir do |dir|
      File.write(File.join(dir, "app.schema.darl"), SCHEMA)
      path = File.join(dir, "app.darl")
      File.write(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
      assert_equal({ "port" => 443, "mode" => "fast" }, Darl.load_file(path))
    end
  end

  def test_bindings_keep_their_types
    holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
    config = Darl.load_text("{}", format: "json", schema_text: holes,
                                  bindings: { "NAME" => "8", "COUNT" => 8 })
    assert_equal({ "name" => "8", "count" => 8 }, config)
  end

  def test_version_is_set
    refute_empty Darl.version
  end
end
