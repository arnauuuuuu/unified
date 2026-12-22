version=v$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
case $(gh release view "$version" --json isDraft --jq .isDraft 2> /dev/null) in
  false)
    echo "::error::La $version ya está publicada. Cambia «version» en Cargo.toml."
    exit 1 ;;
  true) # De otro intento que se quedó a medias.
    gh release delete "$version" --yes ;;
esac
gh release create "$version" --draft --target "$GITHUB_SHA" --title "Unified ${version#v}" \
  --notes "[Cómo instalarla](https://github.com/$GITHUB_REPOSITORY#instalarla)"
echo "version=$version" >> "$GITHUB_OUTPUT"
