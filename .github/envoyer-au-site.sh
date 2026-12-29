#!/usr/bin/env bash
# Envoie les applications et latest.json dans le dossier « telechargements » du
# site. À lancer dans le dossier qui contient les fichiers.
#
# Environnement :
# - SITE_ADRESSE            https://…, adresse publique du site
# - SITE_ENVOI_SERVEUR      sftp://serveur[:port] ou ftp://serveur[:port]
#                           (FTP toujours chiffré par TLS)
# - SITE_ENVOI_CERTIFICAT   ftp seulement, facultatif : nom à vérifier dans le
#                           certificat si le serveur en présente un au nom de
#                           l'hébergeur (envoi.exemple.com pour *.exemple.com)
# - SITE_ENVOI_DOSSIER      dossier du site sur le serveur
# - SITE_ENVOI_UTILISATEUR, SITE_ENVOI_MOT_DE_PASSE
# - SITE_ENVOI_CLE_HOTE     sftp seulement : lignes known_hosts du serveur
set -euo pipefail

fichiers=(Typing-Machine-mac.dmg Typing-Machine-mac.app.tar.gz Typing-Machine-windows.exe Typing-Machine-linux.AppImage latest.json)
site="${SITE_ADRESSE%/}/telechargements"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Mêmes signatures que sur GitHub, avec les adresses du site.
jq --arg base "$site" '.platforms[].url |= ($base + "/" + (split("/") | last))' latest.json > "$tmp/latest.json"

serveur="$SITE_ENVOI_SERVEUR"
if [ -n "${SITE_ENVOI_CERTIFICAT:-}" ]; then
  # Connexion à la même machine sous le nom du certificat, qui reste vérifié.
  hote=${serveur#*://}
  hote=${hote%%[:/]*}
  ip=$(getent ahostsv4 "$hote" | awk 'NR == 1 { print $1 }')
  [ -n "$ip" ] || { echo "::error::serveur d'envoi introuvable" >&2; exit 1; }
  echo "$ip $SITE_ENVOI_CERTIFICAT" | sudo tee -a /etc/hosts > /dev/null
  serveur=${serveur/"$hote"/"$SITE_ENVOI_CERTIFICAT"}
fi

{
  echo 'set cmd:fail-exit yes'
  echo 'set net:max-retries 3'
  echo 'set net:timeout 30'
  case "$SITE_ENVOI_SERVEUR" in
    sftp://*)
      : "${SITE_ENVOI_CLE_HOTE:?clé du serveur absente}"
      printf '%s\n' "$SITE_ENVOI_CLE_HOTE" > "$tmp/known_hosts"
      echo "set sftp:auto-confirm no"
      echo "set sftp:connect-program \"ssh -a -x -o StrictHostKeyChecking=yes -o UserKnownHostsFile=$tmp/known_hosts\""
      ;;
    ftp://*)
      echo 'set ftp:ssl-force yes'
      echo 'set ftp:ssl-protect-data yes'
      echo 'set ssl:verify-certificate yes'
      ;;
    *) echo "::error::SITE_ENVOI_SERVEUR doit commencer par sftp:// ou ftp://" >&2; exit 1 ;;
  esac
  echo "open --env-password -u \"$SITE_ENVOI_UTILISATEUR\" \"$serveur\""
  echo "mkdir -p -f \"$SITE_ENVOI_DOSSIER/telechargements\""
  echo "cd \"$SITE_ENVOI_DOSSIER/telechargements\""
  # Envoi sous un nom provisoire, puis remplacement de tous les fichiers à la
  # suite : les anciens restent disponibles pendant l'envoi.
  for f in "${fichiers[@]}"; do
    source="$PWD/$f"
    [ "$f" = latest.json ] && source="$tmp/latest.json"
    echo "put \"$source\" -o \"$f.nouveau\""
  done
  for f in "${fichiers[@]}"; do
    echo "rm -f \"$f\""
    echo "mv \"$f.nouveau\" \"$f\""
  done
  echo 'bye'
} > "$tmp/envoi.lftp"

LFTP_PASSWORD="$SITE_ENVOI_MOT_DE_PASSE" lftp --norc -f "$tmp/envoi.lftp"

# Vérification depuis l'adresse publique.
for f in "${fichiers[@]}"; do
  source="$f"
  [ "$f" = latest.json ] && source="$tmp/latest.json"
  curl -fsSL --retry 3 -H 'Cache-Control: no-cache' "$site/$f" | cmp - "$source"
  echo "$f : en ligne"
done
