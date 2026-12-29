#!/usr/bin/env bash
# Builds the website into a folder: site/build.sh [out]. Needs gh (signed in) and perl.
# The pages under docs/ come from the repository's docs/*.md, rendered by GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/site}
repo=${GITHUB_REPOSITORY:-rafaelkaiz/ClassicOMSI}
export BLOB="https://github.com/$repo/blob/main"
rm -rf "$out/docs"
mkdir -p "$out/docs" "$out/es" "$out/img"
cp site/style.css site/site.js "$out/"
cp site/img/* "$out/img/"
cp assets/logos/classicomsi-wordmark-{dark,light}.svg assets/icons/app/classicomsi.svg "$out/img/"
cp assets/fonts/InterVariable.ttf "$out/"
touch "$out/.nojekyll"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

version=$(gh api "repos/$repo/releases/latest" --jq .tag_name)
version=${version#v}
export VERSION=$version FILES="https://github.com/$repo/releases/download/v$version/ClassicOMSI-$version"
VERSION_NAME=$(perl -ne 'print $1 if /^## \Q$ENV{VERSION}\E \((.+?)\)/' CHANGELOG.md)
export VERSION_NAME

# fill <template> <words> <root>: {{key}} from the words file, {{$NAME}} from the environment
fill() {
  WORDS=$2 ROOT=$3 perl -0pe '
    BEGIN { local $/ = "\n"; open my $f, "<", $ENV{WORDS} or die; while (<$f>) { s/\r?\n$//; $w{$1} = $2 if /^(\w+)=(.*)/ } }
    s/\{\{(\w+)\}\}/$w{$1} \/\/ die "no text for $1"/ge;
    s/\{\{\$(\w+)\}\}/$ENV{$1} \/\/ die "no value for $1"/ge' "$1"
}
fill site/home.html site/en.txt . > "$out/index.html"
fill site/home.html site/es.txt .. > "$out/es/index.html"

mapfile -t pages < <(grep -v '^#' site/docs.txt | tr -d '\r' | cut -s -d'|' -f1)
render() { gh api --method POST markdown/raw -H "Content-Type: text/plain" --input "docs/$1.md" > "$2/$1.html"; }
export -f render
printf '%s\n' "${pages[@]}" | xargs -P 6 -I{} bash -c 'render "$1" "$2"' _ {} "$tmp"

PAGES="${pages[*]}" TMP_DIR=$tmp OUT=$out perl -e '
  use strict; my %in = map { $_ => 1 } split / /, $ENV{PAGES}; my (@nav, %title);
  local $/ = "\n"; open my $l, "<", "site/docs.txt" or die;
  while (<$l>) { s/\r?\n$//; next if /^#|^$/;
    if (/^(\w+)\|(.*)/) { push @{$nav[-1]{pages}}, [$1, $2]; $title{$1} = $2 } else { push @nav, { name => $_, pages => [] } } }
  local $/; open my $t, "<", "site/doc.html" or die; my $page = <$t>;
  my $fix = sub { my $h = shift;
    return $h if $h =~ /^(https?:|mailto:|#)/;
    my ($p, $a) = $h =~ /^([^#]*)(#.*)?$/; $a //= "";
    return lc($1) . ".html$a" if $p =~ /^(\w+)\.md$/ && $in{$1};
    return $p =~ s!^\.\./!! ? "$ENV{BLOB}/$p$a" : "$ENV{BLOB}/docs/$p$a" };
  my $write = sub { my ($file, $name, $title, $body) = @_;
    my $menu = join "", map { "<h2>$_->{name}</h2><ul>" . join("", map {
      my $on = $_->[0] eq $name ? " aria-current=\"page\"" : "";
      "<li><a href=\"" . lc($_->[0]) . ".html\"$on>$_->[1]</a></li>" } @{$_->{pages}}) . "</ul>" } @nav;
    my %v = (title => $title, menu => $menu, body => $body, source => $name ? "$ENV{BLOB}/docs/$name.md" : "$ENV{BLOB}/docs");
    (my $html = $page) =~ s/\{\{(\w+)\}\}/$v{$1}/g;
    open my $o, ">", "$ENV{OUT}/docs/$file" or die; print $o $html };
  for my $n (keys %in) { open my $f, "<", "$ENV{TMP_DIR}/$n.html" or die; my $b = <$f>;
    $b =~ s/id="user-content-/id="/g; $b =~ s/href="([^"]*)"/"href=\"" . $fix->($1) . "\""/ge;
    $b =~ s/<svg class="octicon octicon-link".*?<\/svg>|<span aria-hidden="true" class="octicon octicon-link"><\/span>/#/gs;
    $write->(lc($n) . ".html", $n, $title{$n}, $b) }
  $write->("index.html", "", "Documentation", "<h1>Documentation</h1>" . join "", map { "<h2>$_->{name}</h2><ul>" .
    join("", map { "<li><a href=\"" . lc($_->[0]) . ".html\">$_->[1]</a></li>" } @{$_->{pages}}) . "</ul>" } @nav);'
echo "$out: version $version, ${#pages[@]} pages of documentation"
