# frozen_string_literal: true

# Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
# checks them against a Darl schema, and returns them as Ruby hashes with
# defaults filled in. It calls the darl C library, found at DARL_LIBRARY or
# by the system's usual library search.
#
#   config = Darl.load_file("app.toml", schema: "app.schema.darl")
#   config["port"] # => 8080

require "fiddle"
require "json"

module Darl
  # A configuration Darl refused, or a request it could not carry out. The
  # message is the diagnostics as text, as the darl command prints them;
  # each diagnostic is a hash with "code", "message", and "labels".
  class Error < StandardError
    attr_reader :diagnostics

    def initialize(message, diagnostics)
      super(message)
      @diagnostics = diagnostics
    end
  end

  LIBRARY_NAMES = {
    /darwin/ => "libdarl.dylib",
    /mswin|mingw|cygwin/ => "darl.dll"
  }.freeze
  DEFAULT_LIBRARY = "libdarl.so"

  class << self
    # Loads the configuration file at path, in the format its extension
    # names. Without schema: or schema_text:, the file's #:schema line or
    # its own types are the schema. Yields each warning, if given a block.
    def load_file(path, **options, &on_warning)
      request({ "path" => path.to_s }, options, on_warning)
    end

    # Loads a configuration held as text, in format: "darl", "json",
    # "toml", "yaml", or "kdl"; name: is what diagnostics show for it.
    def load_text(text, format: nil, name: nil, **options, &on_warning)
      config = { "text" => text, "format" => format, "name" => name }.compact
      request(config, options, on_warning)
    end

    # The darl library's version, such as "0.0.1".
    def version
      Fiddle::Pointer.new(native[:version].call).to_s
    end

    private

    def request(config, options, on_warning)
      body = { "config" => config }
      schema = schema_source(**options.slice(:schema, :schema_text, :schema_name))
      body["schema"] = schema if schema
      body["bindings"] = options[:bindings] if options[:bindings]
      body["env"] = true if options[:env]
      body["template"] = true if options[:template]
      result = JSON.parse(call(JSON.generate(body)))
      raise Error.new(result["error"], result["diagnostics"]) unless result["ok"]

      result["warnings"].each { |warning| on_warning&.call(warning) }
      result["value"]
    end

    def schema_source(schema: nil, schema_text: nil, schema_name: nil)
      return { "path" => schema.to_s } if schema
      return nil unless schema_text

      { "text" => schema_text, "name" => schema_name }.compact
    end

    # Passes the JSON request to the C library and returns its result.
    def call(request_json)
      result = native[:load].call("#{request_json}\0")
      Fiddle::Pointer.new(result).to_s.force_encoding(Encoding::UTF_8)
    ensure
      native[:free].call(result) if result
    end

    def native
      @native ||= begin
        handle = Fiddle.dlopen(ENV.fetch("DARL_LIBRARY") { library_name })
        {
          load: Fiddle::Function.new(handle["darl_load"], [Fiddle::TYPE_VOIDP], Fiddle::TYPE_VOIDP),
          free: Fiddle::Function.new(handle["darl_free"], [Fiddle::TYPE_VOIDP], Fiddle::TYPE_VOID),
          version: Fiddle::Function.new(handle["darl_version"], [], Fiddle::TYPE_VOIDP)
        }
      end
    end

    def library_name
      LIBRARY_NAMES.find { |platform, _| RUBY_PLATFORM.match?(platform) }&.last || DEFAULT_LIBRARY
    end
  end
end
