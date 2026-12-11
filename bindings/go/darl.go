// Package darl loads configurations written in Darl, JSON, TOML, YAML, or
// KDL, checks them against a Darl schema, and decodes them into Go values.
// It calls the darl C library, so building needs libdarl where the linker
// finds it, such as with CGO_LDFLAGS="-L/path/to/lib".
//
//	var cfg struct {
//		Port int    `json:"port"`
//		Mode string `json:"mode"`
//	}
//	err := darl.LoadFile("app.toml", &cfg, darl.Schema("app.schema.darl"))
package darl

/*
#cgo LDFLAGS: -ldarl
#include <stdlib.h>

char *darl_load(const char *request);
void darl_free(char *result);
const char *darl_version(void);
*/
import "C"

import (
	"encoding/json"
	"fmt"
	"unsafe"
)

// Diagnostic is one problem Darl found, pointing at the lines it is about.
type Diagnostic struct {
	Severity string   `json:"severity"`
	Code     string   `json:"code"`
	Name     string   `json:"name"`
	Message  string   `json:"message"`
	Labels   []Label  `json:"labels"`
	Notes    []string `json:"notes"`
}

// Label is a place a Diagnostic points at, with lines and columns counted
// from 1.
type Label struct {
	File      string  `json:"file"`
	Line      int     `json:"line"`
	Column    int     `json:"column"`
	EndLine   int     `json:"end_line"`
	EndColumn int     `json:"end_column"`
	Message   *string `json:"message"`
}

// Error is a configuration Darl refused, or a request it could not carry
// out. Message is the diagnostics as text, as the darl command prints them.
type Error struct {
	Message     string
	Diagnostics []Diagnostic
}

// Option adds to what a load asks for.
type Option func(*request)

type request struct {
	Config   source         `json:"config"`
	Schema   *source        `json:"schema,omitempty"`
	Bindings map[string]any `json:"bindings,omitempty"`
	Env      bool           `json:"env,omitempty"`
	Template bool           `json:"template,omitempty"`
	warnings *[]Diagnostic
}

type source struct {
	Path   string  `json:"path,omitempty"`
	Text   *string `json:"text,omitempty"`
	Format string  `json:"format,omitempty"`
	Name   string  `json:"name,omitempty"`
}

type result struct {
	OK          bool            `json:"ok"`
	Value       json.RawMessage `json:"value"`
	Warnings    []Diagnostic    `json:"warnings"`
	Error       string          `json:"error"`
	Diagnostics []Diagnostic    `json:"diagnostics"`
}

func (e *Error) Error() string {
	return e.Message
}

// Schema checks against the schema file at path, in place of the
// configuration's #:schema line.
func Schema(path string) Option {
	return func(r *request) { r.Schema = &source{Path: path} }
}

// SchemaText checks against a schema held as text; name is what
// diagnostics show for it.
func SchemaText(name, text string) Option {
	return func(r *request) { r.Schema = &source{Name: name, Text: &text} }
}

// Bindings fills ${NAME} holes; each value is a string, number, bool, or
// nil.
func Bindings(values map[string]any) Option {
	return func(r *request) { r.Bindings = values }
}

// Env reads the environment variables the schema claims with @env and
// env_prefix.
func Env() Option {
	return func(r *request) { r.Env = true }
}

// Template reads ${...} in JSON, TOML, YAML, and KDL strings as holes.
func Template() Option {
	return func(r *request) { r.Template = true }
}

// Warnings stores the warnings of a load that succeeds in into.
func Warnings(into *[]Diagnostic) Option {
	return func(r *request) { r.warnings = into }
}

// LoadFile loads the configuration file at path, in the format its
// extension names, checks it, and decodes it into v as encoding/json
// would, with defaults filled in.
func LoadFile(path string, v any, options ...Option) error {
	return load(request{Config: source{Path: path}}, v, options)
}

// LoadText loads a configuration held as text in format: "darl", "json",
// "toml", "yaml", or "kdl".
func LoadText(text, format string, v any, options ...Option) error {
	return load(request{Config: source{Text: &text, Format: format}}, v, options)
}

// Version is the darl library's version, such as "0.1.0".
func Version() string {
	return C.GoString(C.darl_version())
}

func load(r request, v any, options []Option) error {
	for _, option := range options {
		option(&r)
	}
	encoded, err := json.Marshal(r)
	if err != nil {
		return fmt.Errorf("darl: encoding the request: %w", err)
	}
	var decoded result
	if err := json.Unmarshal([]byte(call(string(encoded))), &decoded); err != nil {
		return fmt.Errorf("darl: decoding the result: %w", err)
	}
	if !decoded.OK {
		return &Error{Message: decoded.Error, Diagnostics: decoded.Diagnostics}
	}
	if r.warnings != nil {
		*r.warnings = decoded.Warnings
	}
	if err := json.Unmarshal(decoded.Value, v); err != nil {
		return fmt.Errorf("darl: decoding the configuration: %w", err)
	}
	return nil
}

// call passes the JSON request to the C library and returns its result.
func call(requestJSON string) string {
	request := C.CString(requestJSON)
	defer C.free(unsafe.Pointer(request))
	response := C.darl_load(request)
	defer C.darl_free(response)
	return C.GoString(response)
}
