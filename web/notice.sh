set -eu

sources=$1
notices=$2

texts() {
	crate=$(find -L "$sources" -maxdepth 2 -type d -name "$1-$2" | head -n 1)
	find -L "$crate" -maxdepth 1 -type f -iname 'license*mit*' | grep . ||
		find -L "$crate" -maxdepth 1 -type f -iname 'license*' | grep . ||
		find "$notices" -type f -name "$1.txt"
}

cat <<'NOTICE'
# Notice

`sentence-roles.wasm` is `sentence-roles` by Adrian Hill, under MIT OR Apache-2.0, compiled to WebAssembly.
It holds the standard library of Rust by the Rust Project Developers, under MIT OR Apache-2.0,
the dictionary of jieba by Sun Junyi, under MIT, and the crates below.
A crate that offers a choice is taken under MIT.
The texts of the licenses follow.
NOTICE

printf '\n## jieba, MIT\n\n'
cat "$notices/jieba.txt"

cargo tree --package sentence-roles-web --edges normal,no-proc-macro \
	--target wasm32-unknown-unknown --prefix none --no-dedupe --format '{p}|{l}' |
	sed 's/ (.*)|/|/' | sort -u | while IFS='|' read -r crate license; do
		name=${crate% v*}
		version=${crate##* v}
		case $name in sentence-roles*) continue ;; esac
		files=$(texts "$name" "$version")
		if [ -z "$files" ]; then
			echo "$name $version has no license text" >&2
			exit 1
		fi
		printf '\n## %s %s, %s\n' "$name" "$version" "$license"
		echo "$files" | while read -r file; do
			printf '\n'
			cat "$file"
		done
	done
