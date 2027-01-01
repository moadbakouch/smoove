# Confidentialité

Version 1, 28 décembre 2026

Smoove travaille sur votre PC. Il n'y a ni compte, ni publicité, ni suivi, et rien n'est vendu. Cette page dit ce que Smoove garde, ce qui quitte votre PC et quand, et comment le désactiver ou le supprimer.

## Ce qui reste sur votre PC

Tout ce que Smoove retient est dans un seul dossier, `%LOCALAPPDATA%\Smoove`. *Paramètres → Confidentialité* l'ouvre et supprime ce qu'il contient.

- **Paramètres** (`config.toml`) : vos choix, avec votre nom, votre ville et les adresses de vos calendriers si vous les avez donnés. Gardés jusqu'à ce que vous les réinitialisiez.
- **Tâches et événements** (`todos.json`, `events.json`) : ce que vous avez écrit. Gardés jusqu'à ce que vous les supprimiez.
- **Historique du presse-papiers** (`stash.json` et le dossier `stash`) : les 150 derniers textes et fichiers et les 60 dernières images que vous avez copiés, et ce que vous avez épinglé. Ce que les gestionnaires de mots de passe marquent comme secret n'est jamais gardé, et les codes de connexion seulement si vous les épinglez. Vous pouvez le désactiver.
- **Étagère de fichiers** (`shelf.json`) : les chemins des fichiers, ainsi que les liens et les textes, déposés sur l'étagère de Smoove pour les glisser-déposer plus tard. Ce qui n'existe que dans un autre programme, comme une image d'un navigateur ou la pièce jointe d'un mail, est enregistré dans le dossier `shelf` à côté. Gardés localement jusqu'à suppression ; les copies enregistrées vont alors dans la Corbeille.
- **Notifications** (`notes.json`) : les 200 dernières que des applications vous ont montrées, pour le centre de notifications. Gardées jusqu'à ce que vous les effaciez.
- **Temps d'écran** (`screen.json`) : combien de temps vous avez utilisé quelle application, sur environ deux mois.
- **Questions à une IA** (`talks.json`) : les 60 dernières conversations. Vous pouvez le désactiver.
- **Espaces de travail, tailles StageFlow et dossiers d'applications** (`spaces.json`, `stage_sizes.json`, `folders.json`) : quelles applications et fenêtres vont ensemble, les tailles de fenêtres StageFlow mémorisées si vous activez l'option, et les titres des fenêtres. Gardés jusqu'à ce que vous les supprimiez.
- **Minuteurs** (`timer.json`, `shutdown.json`) : ce qui est en cours en ce moment.
- **Listes qui font gagner du temps** (`folder_index.json`, `ai-models.json`, `run.json`, `emoji.json`) : les programmes de ce PC, les modèles de vos programmes d'IA, l'historique d'*Exécuter* (`Win + R`) et vos émojis récents. Ils restent sur ce PC et sont effacés par *Supprimer ce qui est enregistré*.
- **Limites de vos abonnements d'IA** (`claude.json`, `claude-line.txt`) : ce qui est déjà utilisé, tel que Claude Code l'indique, seulement si vous l'activez.
- **Ce que Smoove a changé dans Windows** (`taskbar.txt`, `windows.json`, `match_windows.json`, `cursors`, `sounds`, `lockscreen.bmp`, `folder-accent.ico`) : comment étaient la barre des tâches et les réglages Windows assortis avant, pour les remettre, ainsi que les fichiers locaux de curseurs, sons, écran de verrouillage et icônes de dossiers générés par Smoove. Si vous choisissez votre propre fichier son, une courte copie en est gardée dans `sounds`.
- **Notes sur les pannes** (`crash.txt`, `winkey.txt`) : où Smoove a planté en dernier, et les 200 dernières fois où la touche Windows a été pressée dans un jeu ou n'est pas arrivée comme il faut. Aucune autre touche n'est notée.
- **Suggestions** (`habits.json`) : combien de fois, et quels jours, vous avez fait quelque chose pour lequel il existe un geste plus rapide. Seulement des nombres et des jours, sans noms d'applications, de fichiers ou de recherches. Vous pouvez le désactiver.
- **Mises à jour** (`update.json`) : quelle version a tourné en dernier, quelles pages de l'introduction vous avez vues, et quelle version de ce texte vous avez acceptée et quand.
- **Voix locale** (`voice`) : moteur Whisper et modèles vocaux locaux optionnels, téléchargés uniquement si vous choisissez d'activer la voix locale. L'audio du micro reste en RAM uniquement pendant que vous parlez et n'est jamais envoyé.
- **Outils optionnels** (`tools`, `tools/phone-mirror`, `tools/bcu`, `phone-mirror.ico`) : binaires locaux optionnels (`ffmpeg`, `scrcpy`, `adb`, Bulk Crap Uninstaller) extraits ou téléchargés en privé dans `%LOCALAPPDATA%\Smoove\tools` uniquement lorsque vous utilisez la conversion média locale, la recopie d'écran Android ou la désinstallation complète.
- **Fonds d’écran animés** (`tools/player`, `cache/films`) : le lecteur vidéo fourni avec Smoove, décompressé lorsque vous utilisez une vidéo comme fond d’écran pour la première fois, et de petites images de vos vidéos pour la liste. Vos vidéos sont seulement lues, jamais copiées ni envoyées.
- **Ventilateurs** (`fans.json`) : à quelle vitesse vous voulez quel ventilateur, pour le petit programme qui s'en charge. Cela reste sur ce PC. Un fichier vide `fans-held` dit seulement qu’un ventilateur a été changé, pour que le démarrage suivant vérifie qu’il a été rendu.
- **Tunnels VPN** (`tunnels`) : des copies des fichiers WireGuard que vous ajoutez à la pilule VPN, avec leurs clés. Elles restent sur ce PC. Pendant que l’un d’eux est connecté, une copie se trouve dans `Program Files\Smoove tunnels`, que seuls les administrateurs peuvent ouvrir.
- **SmooveDrop et Assistant Admin** (`smoovedrop.pem`, `admin-req.json`, `admin-res.json`) : votre certificat TLS auto-signé local pour les transferts LAN, ainsi que des fichiers temporaires locaux utilisés uniquement pendant que l'Assistant Admin exécute une action autorisée.

Ce que vous tapez dans la recherche n'est jamais écrit sur le disque, sauf si vous le demandez à une IA.

Les fichiers récents et les tâches affichés dans le menu d'une application sont lus sur le moment depuis Windows, ne sont jamais enregistrés ni envoyés, et ne vont jamais dans un rapport de bug.

*Smoove Preview* lit les fichiers localement dans un processus isolé uniquement pendant l'aperçu, n'envoie rien et ne télécharge jamais les fichiers uniquement dans le cloud sans demander.

## Ce qui peut quitter votre PC, et quand

- **Recherche de mises à jour :** Smoove demande à GitHub plusieurs fois par jour s'il y a une nouvelle version, et la télécharge là. GitHub voit votre adresse IP, comme à chaque visite d'un site, et la version de Smoove. Vous pouvez le désactiver sous *Paramètres → À propos*.
- **Météo, seulement si vous la configurez :** Open-Meteo reçoit ce que vous tapez pour chercher votre ville, puis la position de la ville.
- **Calendriers et pages de limites, seulement si vous en ajoutez :** l'adresse que vous avez saisie est interrogée. Celui qui la gère voit votre adresse IP.
- **Limites de vos abonnements d'IA, seulement si activé :** quand vous êtes connecté à Claude, Codex ou Antigravity sur ce PC, Smoove interroge leurs points d'usage avec votre propre compte local pour afficher votre quota restant.
- **Recherche sur le web :** ce que vous avez tapé va à votre navigateur et au moteur de recherche choisi, quand vous pressez la touche prévue.
- **Questions à une IA, seulement quand vous en envoyez une :** la question, et ce qui a été dit avant dans la même conversation, vont au programme que vous avez choisi, comme Codex, Claude Code ou Gemini, avec votre propre compte et selon ses conditions. Smoove n'ajoute aucun fichier ni rien d'autre sur vous. Ollama et LM Studio répondent sur ce PC, et Smoove ne propose pas les modèles d'Ollama qui tournent dans son cloud.
- **Voix locale, seulement si vous téléchargez le modèle :** Smoove télécharge le binaire Whisper open-source depuis GitHub et le modèle vocal choisi depuis `huggingface.co` une seule fois dans `%LOCALAPPDATA%\Smoove\voice`. La reconnaissance vocale tourne ensuite 100% hors ligne sur ce PC.
- **Partage LAN (Beam) :** les transferts restent sur votre réseau local via le protocole LocalSend v2 ; les liens mobiles (`apps.apple.com`, `play.google.com`, `localsend.org`) sont encodés hors ligne en QR code et Smoove ne les contacte jamais.
- **Votre adresse avec un VPN, seulement si vous la demandez :** quand vous pressez *La chercher* dans la pilule VPN, ou activez que cela se fasse tout seul, Smoove demande à `cloudflare.com` quelle adresse et quel pays il voit. Rien d'autre n'est envoyé, et la réponse n'est pas enregistrée.
- **Un rapport de bug, seulement quand vous pressez Envoyer :** ce que vous avez écrit, les fichiers ajoutés, votre nom si vous l'avez donné, et les lignes sous *Ceci est joint*. Plus de détails ci-dessous.

## Rapports de bugs

Un rapport va au créateur de Smoove et est stocké chez Cloudflare. Seul le créateur peut le lire. Il y reste jusqu'à ce que le créateur le supprime, et il est supprimé avec ses fichiers si vous le demandez.

Après l'envoi, vous voyez un numéro. Pour faire supprimer le rapport, envoyez-en un autre avec ce numéro.

Contre les abus, le service garde un code fabriqué à partir de votre adresse IP. Ce code change chaque jour, et les anciens sont supprimés à l'arrivée du rapport suivant. L'adresse elle-même n'est pas gardée. Cloudflare, qui gère les serveurs, la voit au moment de l'envoi.

Vérifiez que vos images ne montrent rien que vous ne voulez pas montrer.

## Tout supprimer

*Paramètres → Confidentialité → Supprimer ce que Smoove a enregistré* vous laisse choisir. Quand vous désinstallez Smoove, il demande si tout le dossier doit partir aussi.

## Qui est responsable

Smoove est fait par `moadbakouch` sur GitHub. Pour toute question, utilisez *Signaler un bug* dans Smoove, ou la page du projet : github.com/moadbakouch/smoove.

Si le sens de ce texte change, Smoove vous le montre à nouveau.
