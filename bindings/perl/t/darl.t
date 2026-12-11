use strict;
use warnings;

use File::Spec;
use File::Temp qw(tempdir);
use JSON::PP ();
use Test::More;

use Darl qw(load_file load_text);

my $schema = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

sub write_file {
    my ($path, $text) = @_;
    open my $handle, '>', $path or die "cannot write $path: $!";
    print {$handle} $text;
    close $handle or die "cannot close $path: $!";
}

subtest 'load_text fills defaults' => sub {
    my $config = load_text('{"port": 8080}', format => 'json', schema_text => $schema);
    is_deeply $config, { port => 8080, mode => 'safe' };
};

subtest 'load_text reports a violation' => sub {
    my $error = do { local $@; eval { load_text("port = 70000\n", format => 'toml', schema_text => $schema) }; $@ };
    isa_ok $error, 'Darl::Error';
    my $diagnostic = $error->diagnostics->[0];
    is $diagnostic->{code}, 'DRL2001';
    is $diagnostic->{labels}[0]{line}, 1;
    like $error->message, qr/70000/;
};

subtest 'load_file follows the schema line' => sub {
    my $dir = tempdir(CLEANUP => 1);
    write_file(File::Spec->catfile($dir, 'app.schema.darl'), $schema);
    my $path = File::Spec->catfile($dir, 'app.darl');
    write_file($path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n");
    is_deeply load_file($path), { port => 443, mode => 'fast' };
};

subtest 'bindings keep their types' => sub {
    my $holes  = "name: String = \${NAME}\ncount: Int = \${COUNT}\n";
    my $config = load_text('{}', format => 'json', schema_text => $holes,
        bindings => { NAME => '8', COUNT => 8 });
    is_deeply $config, { name => '8', count => 8 };
    my $encoded = JSON::PP->new->canonical->encode($config);
    is $encoded, '{"count":8,"name":"8"}';
};

subtest 'version is set' => sub {
    ok length Darl::version();
};

done_testing;
