# frozen_string_literal: true

Gem::Specification.new do |spec|
  spec.name = "darl"
  spec.version = "0.0.1"
  spec.summary = "Load and check Darl, JSON, TOML, YAML, and KDL configurations"
  spec.description = "Ruby bindings for Darl, a typed configuration language, through the darl C library."
  spec.homepage = "https://darl-lang.org"
  spec.licenses = ["MIT", "Apache-2.0"]
  spec.authors = ["The Darl authors"]
  spec.files = ["lib/darl.rb", "README.md"]
  spec.required_ruby_version = ">= 3.0"
  spec.add_dependency "fiddle", "~> 1.1"
  spec.metadata = { "source_code_uri" => "https://github.com/darllang/darl" }
end
