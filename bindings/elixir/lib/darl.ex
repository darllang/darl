defmodule Darl do
  @moduledoc """
  Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks
  them against a Darl schema, and returns them as maps with defaults filled
  in. It calls Darl's Rust code through a NIF, so it checks exactly as
  `darl check-config` does.

      {:ok, config} = Darl.load_file("app.toml", schema: "app.schema.darl")
      config["port"] #=> 8080

  Every function takes these options:

    * `:schema`: the schema's path. Without it or `:schema_text`, the
      configuration's `#:schema` line or its own types are the schema.
    * `:schema_text`: the schema as text, with `:schema_name` the name
      diagnostics show for it.
    * `:bindings`: a map from hole names to strings, numbers, booleans, or
      `nil`, filling `${NAME}` holes; a string stays a string.
    * `:env`: when `true`, reads the environment variables the schema
      claims with `@env` and `env_prefix`.
    * `:template`: when `true`, reads `${...}` in JSON, TOML, YAML, and KDL
      strings as holes.
    * `:on_warning`: a function called with each warning, a
      `Darl.Diagnostic`.
  """

  alias Darl.{Diagnostic, Error, JSON, Native}

  @type bindings :: %{optional(String.t()) => String.t() | number() | boolean() | nil}

  @type option ::
          {:schema, Path.t()}
          | {:schema_text, String.t()}
          | {:schema_name, String.t()}
          | {:bindings, bindings()}
          | {:env, boolean()}
          | {:template, boolean()}
          | {:on_warning, (Diagnostic.t() -> any())}

  @type text_option :: option() | {:format, String.t()} | {:name, String.t()}

  @options [:schema, :schema_text, :schema_name, :bindings, :env, :template, :on_warning]
  @text_options [:format, :name | @options]

  @doc """
  Loads the configuration file at `path`, in the format its extension
  names.
  """
  @spec load_file(Path.t(), [option()]) :: {:ok, map()} | {:error, Error.t()}
  def load_file(path, options \\ []) do
    options = Keyword.validate!(options, @options)
    request(%{"path" => to_string(path)}, options)
  end

  @doc "Like `load_file/2`, but returns the map or raises `Darl.Error`."
  @spec load_file!(Path.t(), [option()]) :: map()
  def load_file!(path, options \\ []), do: unwrap!(load_file(path, options))

  @doc """
  Loads a configuration held as text, in `:format` `"darl"`, `"json"`,
  `"toml"`, `"yaml"`, or `"kdl"`; `:name` is what diagnostics show for it.
  Without `:format`, the format is the one `:name`'s extension names, else
  Darl.
  """
  @spec load_text(String.t(), [text_option()]) :: {:ok, map()} | {:error, Error.t()}
  def load_text(text, options \\ []) do
    options = Keyword.validate!(options, @text_options)
    config = compact(%{"text" => text, "format" => options[:format], "name" => options[:name]})
    request(config, options)
  end

  @doc "Like `load_text/2`, but returns the map or raises `Darl.Error`."
  @spec load_text!(String.t(), [text_option()]) :: map()
  def load_text!(text, options \\ []), do: unwrap!(load_text(text, options))

  @doc "Darl's version, such as `\"0.0.1\"`."
  @spec version() :: String.t()
  def version, do: Native.version()

  defp request(config, options) do
    body =
      compact(%{
        "config" => config,
        "schema" => schema(options),
        "bindings" => options[:bindings],
        "env" => if(options[:env], do: true),
        "template" => if(options[:template], do: true)
      })

    case JSON.decode!(Native.load(JSON.encode!(body))) do
      %{"ok" => true, "value" => value, "warnings" => warnings} ->
        report(warnings, options[:on_warning])
        {:ok, value}

      %{"ok" => false, "error" => message, "diagnostics" => diagnostics} ->
        {:error,
         %Error{message: message, diagnostics: Enum.map(diagnostics, &Diagnostic.from_map/1)}}
    end
  end

  defp schema(options) do
    cond do
      path = options[:schema] -> %{"path" => to_string(path)}
      text = options[:schema_text] -> compact(%{"text" => text, "name" => options[:schema_name]})
      true -> nil
    end
  end

  defp report(_warnings, nil), do: :ok

  defp report(warnings, on_warning) do
    Enum.each(warnings, &on_warning.(Diagnostic.from_map(&1)))
  end

  defp unwrap!({:ok, value}), do: value
  defp unwrap!({:error, error}), do: raise(error)

  defp compact(map), do: Map.reject(map, fn {_key, value} -> is_nil(value) end)
end
