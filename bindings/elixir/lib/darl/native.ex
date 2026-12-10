defmodule Darl.Native do
  # The Rustler NIF library built from crates/bindings/elixir: `load`
  # carries out a JSON request and returns the JSON result.
  @moduledoc false

  @on_load :load_nif

  @doc false
  def load_nif do
    :darl
    |> :code.priv_dir()
    |> Path.join("native/libdarl_elixir")
    |> String.to_charlist()
    |> :erlang.load_nif(0)
  end

  def load(_request), do: :erlang.nif_error(:nif_not_loaded)

  def version, do: :erlang.nif_error(:nif_not_loaded)
end
