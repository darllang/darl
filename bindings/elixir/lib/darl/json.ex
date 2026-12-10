defmodule Darl.JSON do
  # The built-in JSON module where Elixir has it (1.18 and later), else Jason.
  @moduledoc false

  if Code.ensure_loaded?(JSON) do
    defdelegate encode!(term), to: JSON
    defdelegate decode!(text), to: JSON
  else
    defdelegate encode!(term), to: Jason
    defdelegate decode!(text), to: Jason
  end
end
