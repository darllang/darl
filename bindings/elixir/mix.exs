defmodule Mix.Tasks.Compile.DarlNif do
  # Builds the NIF library from crates/bindings/elixir with cargo, in
  # release mode for :prod and debug mode otherwise, and copies it to
  # priv/native, where Darl.Native loads it. Cargo rebuilds only what
  # changed, so this costs little on every compile.
  @moduledoc false

  use Mix.Task.Compiler

  @crate_dir Path.expand("../../crates/bindings/elixir", __DIR__)
  @workspace_dir Path.expand("../..", __DIR__)
  @package "darl-elixir"
  @library "darl_elixir"

  @impl Mix.Task.Compiler
  def run(_args) do
    {profile, flags} = if Mix.env() == :prod, do: {"release", ["--release"]}, else: {"debug", []}

    case System.cmd("cargo", ["build", "--package", @package | flags], cd: @crate_dir) do
      {_, 0} -> :ok
      {_, status} -> Mix.raise("cargo build --package #{@package} exited with status #{status}")
    end

    destination = Path.join([Mix.Project.app_path(), "priv", "native"])
    File.mkdir_p!(destination)

    File.cp!(
      Path.join([target_dir(), profile, built_name()]),
      Path.join(destination, loaded_name())
    )

    {:ok, []}
  end

  defp target_dir do
    System.get_env("CARGO_TARGET_DIR", Path.join(@workspace_dir, "target"))
  end

  # What cargo names the library, and the name :erlang.load_nif/2 looks for,
  # which ends in .so on every Unix, macOS included.
  defp built_name do
    case :os.type() do
      {:win32, _} -> "#{@library}.dll"
      {:unix, :darwin} -> "lib#{@library}.dylib"
      {:unix, _} -> "lib#{@library}.so"
    end
  end

  defp loaded_name do
    case :os.type() do
      {:win32, _} -> "lib#{@library}.dll"
      {:unix, _} -> "lib#{@library}.so"
    end
  end
end

defmodule Darl.MixProject do
  use Mix.Project

  @version "0.1.0"
  @source_url "https://github.com/darllang/darl"

  def project do
    [
      app: :darl,
      version: @version,
      elixir: "~> 1.15",
      compilers: [:darl_nif | Mix.compilers()],
      deps: deps(),
      description: "Load configurations and check them against a Darl schema",
      package: package(),
      source_url: @source_url
    ]
  end

  def application do
    [extra_applications: []]
  end

  # Elixir 1.18 and later decode JSON with the built-in JSON module; older
  # versions need Jason.
  defp deps do
    if Version.match?(System.version(), ">= 1.18.0"), do: [], else: [{:jason, "~> 1.4"}]
  end

  defp package do
    [
      licenses: ["MIT", "Apache-2.0"],
      links: %{"GitHub" => @source_url}
    ]
  end
end
