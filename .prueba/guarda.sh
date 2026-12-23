#!/bin/bash
# guarda.sh <carpeta>: deja /tmp/p/r en esa carpeta de la rama de resultados. Varios a la vez: si otro se adelanta, vuelve a intentarlo.
for i in 1 2 3 4 5 6; do
  cd /tmp/p && rm -rf rep && git clone -q --depth 1 -b prueba-resultados-explora "https://x-access-token:$GH_TOKEN@github.com/$GITHUB_REPOSITORY.git" rep && rm -rf "rep/$1" && mkdir -p "rep/$1" && cp -R r/. "rep/$1/" && cd rep
  git add -A && git -c user.name=prueba -c user.email=prueba@localhost commit -qm "Resultado: $1" && git push -q && exit 0; sleep 4
done; exit 1
