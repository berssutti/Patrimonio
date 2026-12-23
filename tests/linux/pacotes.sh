#!/bin/bash
# Executado apenas no contêiner Ubuntu de homologação descartável.
# Migração desde a versão 0.6.0 (esquema 5), sem rede.
set -euo pipefail
test -f /.dockerenv
cd /tmp
cat > /tmp/testar-janela.sh <<'APP'
set -euo pipefail
export XDG_DATA_HOME="$HOME/teste-$1"
export XDG_CONFIG_HOME="$XDG_DATA_HOME/config"
export XDG_CACHE_HOME="$XDG_DATA_HOME/cache"
export GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1
root="$XDG_DATA_HOME/br.app.patrimonio"
if [[ "$2" != create ]]; then
  old=$(cat "$root/active")
else
  test ! -e "$root/active"
fi
patrimonio >"$HOME/log-$1-$2" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; cat "$HOME/log-$1-$2"' EXIT
for i in {1..30}; do
  kill -0 "$app"
  if xdotool search --onlyvisible --name 'Patrim' windowfocus 2>/dev/null; then break; fi
  sleep 0.5
done
sleep 2
if [[ "$2" == create ]]; then
  # Criação: sem cofre não há seletor de espaço;
  # Tab vai ao nome da família e outro Tab à senha mestra.
  xdotool key Tab
  xdotool type --delay 45 'Familia Ficticia'
  xdotool key Tab
else
  # Desbloqueio no candidato: o seletor "Espaço financeiro"
  # precede a senha mestra, então são dois Tabs até o campo de senha.
  # Estes modos (upgrade/reopen) só rodam com o binário candidato.
  xdotool key Tab Tab
fi
xdotool type --delay 45 'TesteIsolado987654'
xdotool key Return
for i in {1..30}; do
  if test -s "$root/active"; then
    active=$(cat "$root/active")
    if test -s "$root/$active/ledger.db" && readlink /proc/"$app"/fd/* | grep -Fx "$root/$active/ledger.db" >/dev/null; then
      if [[ "$2" == upgrade ]]; then
        if [[ "$active" == "$old" ]]; then sleep 0.5; continue; fi
        test -s "$root/$old/ledger.db"
        # A migração de esquema na abertura troca a pasta ativa, como
        # nas versões anteriores, preservando a pasta do esquema 5.
        test -s "$root/spaces.json"
      elif [[ "$2" == reopen ]]; then
        test "$active" = "$old"
      fi
      echo "OK: $1 $2"
      exit 0
    fi
  fi
  sleep 0.5
done
echo "Falha na abertura do perfil $1 $2"
exit 1
APP
testar() {
  runuser -u ubuntu -- dbus-run-session -- xvfb-run -a -s '-screen 0 1440x950x24 -nolisten tcp' bash /tmp/testar-janela.sh "$@"
}
dpkg -i anterior.deb
testar anterior create
dpkg -i candidato.deb
dpkg-query -W patrimonio
test "$(dpkg-query -W -f='${Version}' patrimonio)" = "$CANDIDATO"
testar anterior upgrade
testar anterior reopen
dpkg --purge patrimonio
dpkg -i candidato.deb
testar limpo create
echo "HOMOLOGACAO-OK: instalacao limpa, upgrade 0.6.0 -> $CANDIDATO e reabertura aprovados"
