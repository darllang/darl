package darl

import (
	"errors"
	"os"
	"path/filepath"
	"testing"
)

const schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

type config struct {
	Port int    `json:"port"`
	Mode string `json:"mode"`
}

func TestLoadTextFillsDefaults(t *testing.T) {
	var cfg config
	err := LoadText(`{"port": 8080}`, "json", &cfg, SchemaText("app.schema.darl", schema))
	if err != nil {
		t.Fatal(err)
	}
	if cfg != (config{Port: 8080, Mode: "safe"}) {
		t.Fatalf("got %+v", cfg)
	}
}

func TestLoadTextReportsAViolation(t *testing.T) {
	var cfg config
	err := LoadText("port = 70000\n", "toml", &cfg, SchemaText("app.schema.darl", schema))
	var refused *Error
	if !errors.As(err, &refused) {
		t.Fatalf("want *Error, got %v", err)
	}
	first := refused.Diagnostics[0]
	if first.Code != "DRL2001" || first.Labels[0].Line != 1 || first.Labels[0].Column != 8 {
		t.Fatalf("got %+v", first)
	}
}

func TestLoadFileFollowsTheSchemaLine(t *testing.T) {
	dir := t.TempDir()
	write(t, filepath.Join(dir, "app.schema.darl"), schema)
	path := filepath.Join(dir, "app.darl")
	write(t, path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n")
	var cfg config
	if err := LoadFile(path, &cfg); err != nil {
		t.Fatal(err)
	}
	if cfg != (config{Port: 443, Mode: "fast"}) {
		t.Fatalf("got %+v", cfg)
	}
}

func TestBindingsKeepTheirTypes(t *testing.T) {
	var cfg struct {
		Name  string `json:"name"`
		Count int    `json:"count"`
	}
	holes := "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
	err := LoadText("{}", "json", &cfg,
		SchemaText("holes.schema.darl", holes),
		Bindings(map[string]any{"NAME": "8", "COUNT": 8}))
	if err != nil {
		t.Fatal(err)
	}
	if cfg.Name != "8" || cfg.Count != 8 {
		t.Fatalf("got %+v", cfg)
	}
}

func TestVersionIsSet(t *testing.T) {
	if Version() == "" {
		t.Fatal("empty version")
	}
}

func write(t *testing.T, path, text string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}
