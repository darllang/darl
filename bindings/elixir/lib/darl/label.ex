defmodule Darl.Label do
  @moduledoc """
  The text a `Darl.Diagnostic` points at: lines and columns count from 1,
  and `message`, when not `nil`, says what is wrong there.
  """

  defstruct [:file, :line, :column, :end_line, :end_column, :message]

  @type t :: %__MODULE__{
          file: String.t(),
          line: pos_integer(),
          column: pos_integer(),
          end_line: pos_integer(),
          end_column: pos_integer(),
          message: String.t() | nil
        }

  @doc false
  @spec from_map(map()) :: t()
  def from_map(label) do
    %__MODULE__{
      file: label["file"],
      line: label["line"],
      column: label["column"],
      end_line: label["end_line"],
      end_column: label["end_column"],
      message: label["message"]
    }
  end
end
