package Darl;

# Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
# checks them against a Darl schema, and returns them as Perl hashes with
# defaults filled in. It calls the darl C library, found at DARL_LIBRARY or
# by the system's usual library search.

use strict;
use warnings;

use Exporter qw(import);
use FFI::CheckLib qw(find_lib_or_die);
use FFI::Platypus 2.00;
use JSON::PP ();

use Darl::Error;

our $VERSION   = '0.0.1';
our @EXPORT_OK = qw(load_file load_text);

my $json = JSON::PP->new->utf8->canonical;
my %native;

# Loads the configuration file at $path, in the format its extension names.
sub load_file {
    my ($path, %options) = @_;
    return _request({ path => "$path" }, \%options);
}

# Loads a configuration held as text, in format "darl", "json", "toml",
# "yaml", or "kdl"; name is what diagnostics show for it.
sub load_text {
    my ($text, %options) = @_;
    my %config = (text => $text);
    for my $key (qw(format name)) {
        $config{$key} = $options{$key} if defined $options{$key};
    }
    return _request(\%config, \%options);
}

# The darl library's version, such as "0.0.1".
sub version {
    return _native()->{version}->call;
}

sub _request {
    my ($config, $options) = @_;
    my %body   = (config => $config);
    my $schema = _schema_source($options);
    $body{schema}   = $schema               if $schema;
    $body{bindings} = $options->{bindings}  if $options->{bindings};
    $body{env}      = JSON::PP::true        if $options->{env};
    $body{template} = JSON::PP::true        if $options->{template};

    my $result = $json->decode(_call($json->encode(\%body)));
    die Darl::Error->new($result->{error}, $result->{diagnostics} // [])
        unless $result->{ok};

    if (my $on_warning = $options->{on_warning}) {
        $on_warning->($_) for @{ $result->{warnings} // [] };
    }
    return $result->{value};
}

sub _schema_source {
    my ($options) = @_;
    return { path => "$options->{schema}" } if defined $options->{schema};
    return undef unless defined $options->{schema_text};

    my %source = (text => $options->{schema_text});
    $source{name} = $options->{schema_name} if defined $options->{schema_name};
    return \%source;
}

# Passes the JSON request to the C library and returns its result.
sub _call {
    my ($request) = @_;
    my $native = _native();
    my $result = $native->{load}->call($request);
    my $text   = $native->{ffi}->cast(opaque => 'string', $result);
    $native->{free}->call($result);
    return $text;
}

sub _native {
    return \%native if %native;

    my $ffi = FFI::Platypus->new(
        api => 2,
        lib => $ENV{DARL_LIBRARY} // find_lib_or_die(lib => 'darl'),
    );
    %native = (
        ffi     => $ffi,
        load    => $ffi->function(darl_load    => ['string'] => 'opaque'),
        free    => $ffi->function(darl_free    => ['opaque'] => 'void'),
        version => $ffi->function(darl_version => []         => 'string'),
    );
    return \%native;
}

1;

__END__

=head1 NAME

Darl - load configurations checked against a Darl schema

=head1 SYNOPSIS

    use Darl qw(load_file load_text);

    my $config = load_file('app.toml', schema => 'app.schema.darl');
    my $other  = load_text('{"port": 80}', format => 'json', schema_text => $schema,
        on_warning => sub { warn $_[0]{message} });

=head1 DESCRIPTION

C<load_file> and C<load_text> take the options C<schema> (a path),
C<schema_text> and C<schema_name>, C<bindings> (a hash), C<env>, C<template>,
and C<on_warning> (called with each warning as a hash). C<load_text> also
takes C<format> and C<name>. A refused configuration dies with a
L<Darl::Error>.

=cut
