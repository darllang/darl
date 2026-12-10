<?php

declare(strict_types=1);

namespace Darl;

/**
 * The text a Diagnostic points at. Lines and columns count from 1, and
 * $message, when not null, says what is wrong there.
 */
final readonly class Label
{
    public function __construct(
        public string $file,
        public int $line,
        public int $column,
        public int $endLine,
        public int $endColumn,
        public ?string $message,
    ) {
    }

    /** @param array<string, mixed> $label one label of a diagnostic */
    public static function fromArray(array $label): self
    {
        return new self(
            $label['file'],
            $label['line'],
            $label['column'],
            $label['end_line'],
            $label['end_column'],
            $label['message'],
        );
    }
}
