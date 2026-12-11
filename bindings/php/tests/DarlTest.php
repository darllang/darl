<?php

declare(strict_types=1);

namespace Darl\Tests;

use Darl\Darl;
use Darl\DarlException;
use PHPUnit\Framework\TestCase;

final class DarlTest extends TestCase
{
    private const SCHEMA = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

    public function testLoadTextFillsDefaults(): void
    {
        $config = Darl::loadText('{"port": 8080}', format: 'json', schemaText: self::SCHEMA);
        $this->assertSame(['port' => 8080, 'mode' => 'safe'], $config);
    }

    public function testLoadTextReportsAViolation(): void
    {
        try {
            Darl::loadText("port = 70000\n", format: 'toml', schemaText: self::SCHEMA);
            $this->fail('expected a DarlException');
        } catch (DarlException $error) {
            $diagnostic = $error->getDiagnostics()[0];
            $this->assertSame('DRL2001', $diagnostic->code);
            $this->assertSame(1, $diagnostic->labels[0]->line);
            $this->assertStringContainsString('70000', $error->getMessage());
        }
    }

    public function testLoadFileFollowsTheSchemaLine(): void
    {
        $dir = sys_get_temp_dir() . '/darl-' . bin2hex(random_bytes(8));
        mkdir($dir);
        try {
            file_put_contents("$dir/app.schema.darl", self::SCHEMA);
            file_put_contents("$dir/app.darl", "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n");
            $this->assertSame(['port' => 443, 'mode' => 'fast'], Darl::loadFile("$dir/app.darl"));
        } finally {
            array_map(unlink(...), glob("$dir/*"));
            rmdir($dir);
        }
    }

    public function testBindingsKeepTheirTypes(): void
    {
        $holes = "name: String = \${NAME}\ncount: Int = \${COUNT}\n";
        $config = Darl::loadText('{}', format: 'json', schemaText: $holes, bindings: ['NAME' => '8', 'COUNT' => 8]);
        $this->assertSame(['name' => '8', 'count' => 8], $config);
    }

    public function testVersionIsSet(): void
    {
        $this->assertNotSame('', Darl::version());
    }
}
