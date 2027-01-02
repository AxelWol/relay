# Utiliser Relay

[Dansk](../da/user-guide.md) · [Deutsch](../de/benutzerhandbuch.md) · [English](../user-guide.md) · [Español](../es/user-guide.md) · [Italiano](../it/user-guide.md) · [Nederlands](../nl/user-guide.md) · [Polski](../pl/user-guide.md) · [Português](../pt/user-guide.md)

Relay sert à écrire à des collègues et à des partenaires. Il vous faut l'adresse de votre serveur et, le plus souvent, une invitation de votre administration.

## Créer votre compte

1. Ouvrez le lien d'invitation. Certains serveurs permettent de créer un compte sans invitation.
2. Saisissez votre nom, un nom d'utilisateur et un mot de passe d'au moins 12 caractères. Quatre mots pris au hasard sont sûrs et faciles à retenir.
3. **Notez le code de récupération.** Si vous oubliez votre mot de passe, ce code rouvre vos messages. Gardez-le comme un double de clé, sur papier et non en photo.
4. Choisissez *Commencer à discuter*. Sur certains serveurs, le [bot d'accueil](#le-bot-daccueil) vous salue.

**Sans invitation**, vous commencez peut-être comme *nouveau membre*. Vous ne trouvez alors que les canaux ouverts aux nouvelles personnes, jusqu'à ce que votre administration vous donne plus d'accès.

Votre organisation vous demande peut-être si elle peut restaurer votre compte. Vous pouvez refuser. Si vous acceptez, plusieurs administrateurs ensemble pourraient lire vos messages, et un avis vous le rappelle. Vous pouvez changer d'avis à tout moment sous *Paramètres → Connexion et sécurité*.

## Se connecter

L'application installée peut retenir le serveur et votre nom et, si vous le voulez, le mot de passe. Elle le garde dans l'espace protégé de votre système, par exemple le Gestionnaire d'identification de Windows. Dans un navigateur, c'est le navigateur qui propose de le retenir. N'utilisez pas cela sur un ordinateur partagé.

En général, vous restez connecté et voyez rarement cette page.

## Langue et couleurs

Relay parle allemand, anglais, danois, espagnol, français, italien, néerlandais, polonais et portugais. Il démarre dans la langue de votre appareil. Choisissez-en une autre sous les champs de connexion ou sous *Paramètres → Affichage*. Vous y choisissez aussi des couleurs claires ou sombres. Votre choix vaut pour tous vos appareils et pour les e-mails de Relay.

## Écrire

* **À quelqu'un :** *Nouveau message*, tapez un nom, *Commencer la conversation*. Pour une personne d'un autre serveur, tapez l'adresse complète, par exemple `@kim:chat.example.org`.
* **Dans un canal :** choisissez-le à gauche, ou *Trouver des canaux*. Vous y voyez les canaux dont vous faites partie et ceux que vous pouvez rejoindre. Les autres canaux privés n'apparaissent pas ; demandez à un membre de vous ajouter.
* Entrée envoie, Maj+Entrée commence une nouvelle ligne. Sur un téléphone, Entrée commence une nouvelle ligne et le bouton envoie.
* À chaque message, vous pouvez répondre, réagir, modifier et supprimer. La suppression l'efface pour tout le monde.

Quand vous ouvrez une conversation, une ligne **Nouveaux messages** montre où vous vous êtes arrêté, et chaque nouveau message est marqué. Relay commence là, et non à la fin.

### Fils de discussion

Si quelqu'un a répondu à un message, une ligne en dessous indique le nombre de réponses. Choisissez-la pour voir le message et toutes ses réponses à côté de la conversation, et pour en écrire une autre. Sur une réponse, *•••* et *Afficher le fil* mènent au même endroit.

### Ajouter des personnes

Le bouton avec la personne et le plus, au-dessus d'une conversation, ajoute des personnes. Dans une conversation privée, vous choisissez :

* **Commencer une nouvelle conversation avec tout le monde :** elles ne voient rien de ce qui a été écrit jusque-là.
* **Les ajouter à cette conversation :** elles peuvent lire tout ce qui a été écrit avant. Cela fonctionne jusqu'à 10 personnes.

Les personnes avec qui vous n'avez ni équipe ni canal en commun doivent d'abord accepter. Jusque-là, elles figurent dans les détails avec la mention *demande envoyée*.

### Mise en forme, emojis, mentions et commandes

Les boutons sous le champ de message font tout cela pour vous. Vous pouvez aussi taper les signes :

| Vous voulez | Bouton | Ou tapez |
|---|---|---|
| **Gras** | B | `**texte**`, ou Ctrl+B |
| *Italique* | I | `*texte*`, ou Ctrl+I |
| Titre, sous-titre | grand H, petit H | `# texte`, `## texte` |
| Liste à puces | • | `- texte`. Maj+Entrée commence l'entrée suivante, deux fois termine la liste |
| Liste numérotée | 1. | `1. texte` |
| Code | | `` ` `` avant et après le texte, ou trois de ces signes autour de plusieurs lignes |
| Emoji | le visage | `:` et le début d'un mot, par exemple `:cœur` |
| Mentionner quelqu'un | @ | `@` et le début d'un nom |
| Aide | ? | `/help` |

Sur un Mac, utilisez ⌘ au lieu de Ctrl. La touche Tab prend la première suggestion.

* **Une mention** comme `@anna` fonctionne pour les membres de la conversation. Anna voit le message marqué et un @ à côté du nombre de nouveaux messages.
* **Réagissez** à un message avec •••. Le **+** y propose tous les emojis.
* **Les commandes** commencent par `/` au début d'un message. `/help` fonctionne partout et n'est pas envoyé. D'autres viennent de plugins, par exemple `/poll`, ou du [bot d'accueil](#le-bot-daccueil). Elles ne fonctionnent que dans les cartes postales, car le serveur ne peut pas lire les lettres. `/help` montre celles de votre serveur.
* **Les bots** sont des membres avec le signe *Bot*. Écrivez-leur comme à une personne : mentionnez-les ou commencez une conversation.

Si un message n'a pas pu être envoyé, il porte *Non envoyé* et un bouton pour réessayer. Gardez Relay ouvert jusqu'à ce que tout soit envoyé.

## Qui peut lire cela ?

Le signe à côté du titre vous le dit :

| Signe | Signification | Convient pour |
|---|---|---|
| **Carte postale** | L'exploitant du serveur peut lire | Les annonces, tout ce qui peut être public dans votre organisation |
| **Lettre** | Seuls les membres peuvent lire. Les nouveaux membres voient les messages précédents | Le travail quotidien |
| **Lettre cachetée** | Seuls les membres. Pas d'invités, de bots ni d'autres serveurs, et les nouveaux membres ne voient rien d'avant | Le personnel, les contrats, la santé |

Les messages entre personnes sont toujours des lettres. Le niveau d'un canal ne peut jamais être changé.

**Si Relay vous avertit** au-dessus du champ de texte que quelqu'un peut lire ici alors que personne de votre connaissance ne l'a ajouté, rien n'est envoyé tant que vous n'avez pas vérifié. Demandez par téléphone. Si la personne a sa place ici, choisissez *Elles ont leur place ici*. Sinon, prévenez votre administrateur. Si le chiffrement d'un canal est endommagé, un administrateur du canal peut le rétablir. Les messages précédents restent lisibles.

**Tout le monde voit-il la même chose ?** Chaque message d'une lettre indique, avec la signature de son auteur, ce que celui-ci avait vu auparavant. Si cela ne concorde pas, Relay marque l'endroit et vous avertit au-dessus du champ de texte : il manque quelque chose, l'ordre a été modifié, ou d'autres voient une conversation différente. Rien n'est bloqué. Ouvrez les détails, choisissez *Tout le monde voit-il la même chose ?* et comparez le numéro avec les autres par téléphone. S'il est différent, prévenez votre administrateur. Choisissez ensuite *J'ai vérifié* ; la marque dans la conversation reste. L'absence du tout dernier message ne se remarque que lorsque quelqu'un écrit de nouveau.

Si un message a disparu, Relay dit pourquoi : qui l'a supprimé, qu'il a expiré, ou que personne n'a signé la suppression. Ce dernier cas peut aussi venir d'une version plus ancienne de l'application. Si l'horloge de l'expéditeur indique autre chose que le serveur, les deux heures sont affichées.

**Clés uniquement sur les appareils :** en créant une *Lettre cachetée*, vous pouvez choisir *Garder les clés uniquement sur les appareils*. Un nouvel appareil n'affiche alors rien d'antérieur, et qui perd tous ses appareils ne peut plus lire les messages. Tout le monde dans le canal doit pour cela avoir une application à jour.

## Images, vidéos et fichiers PDF

*Ajouter un fichier*, ou collez une image. Décrivez les images, s'il vous plaît, pour les personnes qui ne peuvent pas les voir.

Les images, les vidéos et les PDF apparaissent en petit dans le message. **Cliquez dessus pour les voir en grand.** Vous pouvez continuer à écrire pendant que la fenêtre est ouverte.

* **Déplacez-la** par sa barre de titre, **redimensionnez-la** à chaque bord et coin. Les boutons **−**, **+**, **⇄** (autre côté) et **⤢** (plein écran) font la même chose sans glisser.
* **Faites défiler**, ou utilisez les flèches, pour passer à l'image, à la vidéo ou à la page suivante. Cela parcourt tout ce qui est chargé dans la conversation.
* **Échap** la ferme.

Les gros fichiers ne sont chargés que lorsque vous les ouvrez, de même que tous les fichiers de personnes que vous connaissez peu. Avant l'envoi, Relay retire le lieu, l'heure et l'appareil des photos, des films et des fichiers PDF. Sous le fichier, vous pouvez choisir d'envoyer l'original. *Paramètres → Protection des données* permet de changer les deux.

## Votre liste

Vous seul voyez comment votre liste est organisée, et elle est la même sur tous vos appareils.

* **Derniers non lus :** ce qui est nouveau se trouve en haut. *Organiser cette liste* fixe combien : 5, 10 ou aucun.
* **Favoris :** l'étoile au-dessus d'une conversation.
* **Vos propres catégories**, pour les personnes et les canaux : dans les détails d'une conversation, sous *Dans ma liste*. *Organiser cette liste* les renomme et les trie. Un favori avec une catégorie se trouve aux deux endroits.
* **Replier un groupe :** cliquez sur son titre, par exemple *Favoris*, *Canaux*, *Personnes* ou une catégorie. La flèche pointe vers le bas quand le groupe est ouvert et vers le haut quand il est replié. Un groupe replié montre toujours la conversation ouverte.
* **Le nombre jaune** à côté d'un canal ou d'une personne indique combien de messages vous n'avez pas lus ; le nom est en gras jusque-là. Avec *@*, quelqu'un vous a mentionné. Le titre d'un groupe replié montre la somme de tout ce qu'il contient.
* **Le menu •••** à droite de chaque canal et personne réunit l'essentiel : informations, marquer comme lu, favori, catégorie, notifications, ajouter des personnes, archiver et quitter. Il apparaît quand la souris est sur l'entrée ; sur les téléphones, il est toujours là. Au clavier, allez-y avec Tab et déplacez-vous à l'intérieur avec les flèches.
* **Archiver :** *Mettre dans mes archives* écarte une conversation, seulement pour vous. Une conversation privée revient quand quelqu'un écrit. Un administrateur d'un canal peut aussi le fermer pour tout le monde.

*Archives* dans la liste montre ce qui s'y trouve. Vous pouvez l'ouvrir, le rétablir, l'enregistrer ou le **supprimer définitivement**. Supprimer une conversation privée signifie que vous la quittez ; les autres gardent leur part. Supprimer un canal l'efface pour tout le monde et sur tous les serveurs, et seuls ses administrateurs peuvent le faire.

**Enregistrer une sauvegarde** écrit une conversation dans un fichier ZIP, sur demande avec toutes les images et tous les fichiers. Il s'ouvre dans tout navigateur, sans Relay. Le fichier n'est pas chiffré : gardez-le en lieu sûr.

## Votre image

Sans image, Relay montre vos initiales. Sous *Paramètres → Profil*, vous pouvez utiliser une photo ou choisir l'un des visages dessinés. Les autres ne la voient que si vous avez une équipe ou un canal en commun ; *Paramètres → Protection des données* permet de changer cela. Elle n'est pas chiffrée de bout en bout.

## Votre carte

Avec une carte, vous vous présentez : ce que vous faites, où vous travaillez et comment vous joindre. C'est vous qui décidez si vous en avez une et ce qu'elle dit.

* **Écrivez-la** sous *Paramètres → Ma carte*. Tout est facultatif : une phrase, les pronoms, la fonction, le service, l'organisation, la ville et le pays, les langues, les compétences, les centres d'intérêt, ce pour quoi vous êtes disponible, quelques lignes sur vous, ainsi que des adresses e-mail, des numéros de téléphone et des sites web. *Privé* à côté d'un contact dit qu'il n'est pas professionnel. Les autres le voient quand même.
* **Publiez-la :** *Publier* montre la carte dans le canal *Community*. *Enregistrer comme brouillon* la garde pour vous seul.
* **Modifiez-la** au même endroit, à tout moment. Une carte publiée change aussitôt pour tout le monde.
* **Retirer de Community :** la carte redevient un brouillon.
* **Supprimer la carte** l'efface pour de bon.

Le [bot d'accueil](#le-bot-daccueil) fait tout cela aussi. Écrivez-lui `/card`.

### Community

Le canal *Community* rassemble les cartes publiées. Cherchez dans les cartes, ou filtrez par organisation, lieu, compétence ou centre d'intérêt, langue et disponibilité. Choisissez un nom pour voir toute la carte.

Vous voyez aussi la carte d'une personne en cliquant sur son image ou son nom, à côté d'un message ou dans la liste des membres. *Enregistrer comme vCard* la met dans votre carnet d'adresses, avec tout programme qui lit les vCards.

Tous les membres de votre serveur voient les cartes. Les invités, les nouveaux membres et les autres serveurs ne les voient pas, mais les invités et les nouveaux membres peuvent publier la leur. Les cartes sont des cartes postales : l'exploitant du serveur peut les lire. Un administrateur peut retirer une carte de *Community* ; vous la gardez alors comme brouillon.

## Canaux et équipes

*Nouveau canal* demande à quel point il est confidentiel et qui peut le trouver. Comme administrateur d'un canal, vous pouvez ajouter et retirer des personnes et fixer combien de temps les messages sont conservés. Quand quelqu'un est retiré, les clés changent aussitôt.

Si *Les personnes de serveurs connectés peuvent participer* est activé, des copies des messages se trouvent aussi sur leurs serveurs. Les détails montrent lesquels.

**Canaux d'autres serveurs :** *Trouver des canaux* cherche aussi sur les serveurs connectés et nomme le serveur à côté de chaque résultat. Un canal peut y être trouvé si c'est une carte postale, si tout le monde peut le rejoindre et si les personnes de serveurs connectés peuvent participer. Un administrateur du canal peut activer ce dernier point plus tard, dans les détails sous *Nom et conservation*.

**Groupes :** si votre organisation en utilise, vous pouvez faire entrer tout un groupe dans votre canal, dans ses détails. Qui rejoint le groupe plus tard entre aussi. Dans les canaux chiffrés, Relay vous demande d'abord de confirmer les nouvelles personnes, pour que personne n'entre sans être remarqué.

## Notifications

*Paramètres → Notifications* décide pour toutes les conversations, et les détails d'une conversation pour celle-ci seulement.

* **Sur vos appareils :** tout de suite, chaque heure, jour ou semaine, ou jamais. Cela fonctionne tant que Relay est ouvert, aussi en arrière-plan. Votre navigateur vous demande d'abord l'autorisation.
* **Par e-mail :** les mêmes choix. Saisissez d'abord votre adresse sous *Adresse e-mail* et confirmez-la avec un code. Vous ne recevez un e-mail que pour les messages que vous n'avez pas lus.

Une notification dit où il y a du nouveau et combien, jamais ce qui a été écrit.

Sur les téléphones et les tablettes, l'application ne peut pas encore vous avertir. Utilisez-y l'e-mail.

## Recherche

La recherche parcourt toutes vos conversations. Les messages chiffrés sont cherchés sur votre appareil ; la première fois peut donc durer un peu. *Chercher aussi dans les archives* inclut ce que vous ou d'autres avez archivé. Dans les *cartes postales*, le serveur cherche aussi et apprend donc les mots. *Paramètres → Protection des données* permet de désactiver cela.

## Un autre appareil

Utilisez Relay sur autant d'appareils que vous voulez, en même temps : ordinateurs avec Windows, macOS et Linux, téléphones, tablettes et navigateurs. Ouvrez-le là et connectez-vous. Vos conversations et leur historique apparaissent d'eux-mêmes, et vos appareils se tiennent à jour entre eux : ce que vous avez lu, les favoris, les catégories, les archives, l'image, les couleurs, la langue et les numéros de sécurité que vous avez comparés. Sous *Paramètres → Vos appareils*, vous pouvez déconnecter un appareil perdu.

**S'il a été volé**, le déconnecter ne suffit pas, car le voleur a peut-être vos clés. Choisissez *Un appareil a été volé* au même endroit. Il vous faut votre code de récupération ou un fichier de clé, et vous choisissez un nouveau mot de passe. Votre compte repart alors avec de nouvelles clés : l'ancien mot de passe, l'ancien code et l'ancien fichier de clé ne valent plus rien. Vos messages restent sur cet appareil. Vos contacts doivent confirmer une fois que c'est bien vous : appelez-les.

## Ne jamais perdre l'accès

Vos messages sont verrouillés par votre mot de passe. Nous ne pouvons pas les ouvrir pour vous. Gardez donc **au moins deux** de ces clés :

| Clé | Bon à savoir |
|---|---|
| **Code de récupération** | Sur papier. Un nouveau remplace l'ancien |
| **Fichier de clé** | *Paramètres → Connexion et sécurité → Enregistrer un fichier de clé.* Mettez-le sur une clé USB en lieu sûr, pas au même endroit que votre ordinateur. Une phrase secrète le protège si quelqu'un le trouve. Un nouveau fichier remplace l'ancien |
| **Clé d'accès (passkey)** | Seulement dans le navigateur |
| **Un appareil connecté** | Vous permet de choisir un nouveau mot de passe avec un code reçu par e-mail |

**Pour récupérer une clé** après un problème, ouvrez Relay, choisissez *Mot de passe oublié ?*, puis *Utiliser le code de récupération* ou *Utiliser le fichier de clé*. Tout est de nouveau là.

**Si tout est perdu** et que vous avez confirmé une adresse e-mail, choisissez *Repartir à zéro par e-mail*. Vous gardez votre compte et vos canaux, mais commencez avec de nouvelles clés : les anciens messages chiffrés restent verrouillés. Les autres membres voient que votre clé a changé et doivent vous laisser entrer de nouveau. Si vous retrouvez plus tard l'ancien mot de passe, le code ou le fichier de clé, *Paramètres → Messages d'avant votre nouveau départ* les ouvre.

## Plus de sécurité

Sous *Paramètres → Connexion et sécurité* :

* **Clé d'accès (passkey) :** connectez-vous par empreinte digitale, visage ou clé de sécurité. Certains navigateurs et appareils ne le permettent pas pour les comptes chiffrés, et les applications installées pas encore.
* **Second facteur :** un code d'une application sur votre téléphone, en plus du mot de passe.
* **Verrouillage de l'application :** un code court pour cet appareil, sous *Paramètres → Protection des données*. Il protège si vous laissez l'appareil ouvert. En cas d'oubli, déconnectez-vous puis reconnectez-vous.

Si quelqu'un change votre mot de passe ou se connecte sur un nouvel appareil, tous vos appareils vous le disent, et vous recevez un e-mail si vous avez indiqué une adresse. Si ce n'était pas vous, choisissez *Ce n'était pas moi*.

**Est-ce vraiment la bonne personne ?** Ouvrez une personne et comparez le numéro de sécurité par téléphone. Si les numéros sont identiques, personne n'écoute entre vous. Si Relay avertit qu'une clé a changé, demandez à la personne par téléphone avant de continuer.

La page web vient de votre serveur. Si vous devez vous protéger de l'exploitant du serveur, utilisez l'application installée.

## Personnes inconnues

**Demandes :** une personne avec qui vous n'avez ni équipe ni canal en commun ne peut pas simplement vous écrire. Elle apparaît sous *Demandes* en haut de votre liste, avec son nom, son serveur et une courte présentation. Elle ne sait pas si vous l'avez vue. Acceptez, refusez, bloquez ou signalez. Quand vous écrivez à quelqu'un pour la première fois, vous pouvez vous présenter de la même façon. Les exploitants des serveurs peuvent lire cette présentation.

**Bloquer :** dans le menu *•••* d'une conversation privée et pour chaque personne. Une personne bloquée ne peut ni vous écrire ni vous ajouter quelque part, et n'en sait rien. Dans les canaux communs, ses messages sont masqués. Vous pouvez aussi bloquer un serveur entier. La liste est sous *Paramètres → Protection des données*.

**Signaler :** informe l'administration de votre serveur au sujet d'une personne. Vous choisissez les messages qu'elle pourra voir.

### Reconnaître une arnaque

Les escrocs procèdent souvent de la même façon :

* Ils vous pressent ou vous demandent de garder le secret.
* Ils demandent de l'argent, des cartes cadeaux ou des cryptomonnaies, souvent avec une histoire triste ou palpitante.
* Ils demandent un code ou un mot de passe. Aucune personne honnête n'en a besoin.
* Ils écrivent sous le nom de quelqu'un que vous connaissez, depuis un nouveau compte ou un autre serveur.
* Ils veulent vite continuer dans une autre application.

**Ce qui aide :** Appelez la personne à un numéro que vous avez déjà. Bloquez et signalez qui ment. Si vous avez déjà payé, appelez tout de suite votre banque et la police.

Si un message d'une nouvelle personne y ressemble, Relay vous avertit. C'est votre appareil qui le remarque ; rien n'est envoyé.

## Accessibilité

Relay fonctionne avec le clavier et les lecteurs d'écran, en couleurs claires et sombres et avec du texte à 200 pour cent. Tab mène de zone en zone, et le premier Tab propose *Aller aux messages*. Dans les listes, utilisez les flèches. Les nouveaux messages sont lus à voix haute. La taille du texte, le contraste et la réduction des animations suivent votre appareil. Signalez les obstacles à votre administration, s'il vous plaît.

## Paramètres

*Paramètres*, en bas de la liste, comprend huit rubriques. Sur les ordinateurs, leurs noms sont à gauche ; sur les téléphones, ils sont derrière le bouton ☰ en haut.

| Rubrique | Ce que vous y faites |
|---|---|
| Profil | Votre image et votre nom, votre adresse pour les personnes d'autres serveurs, se déconnecter |
| Ma carte | Vous présenter aux autres |
| Affichage | Langue et couleurs |
| Notifications | Sur vos appareils et par e-mail, votre adresse e-mail |
| Protection des données | Qui peut vous écrire, ce qu'apprennent les autres et le serveur, verrouillage, ce qui est enregistré |
| Connexion et sécurité | Mot de passe, second facteur, clé d'accès, code de récupération, fichier de clé |
| Vos appareils | Voir où vous êtes connecté et déconnecter un appareil |
| Vos données | Tout télécharger, effacer votre compte |

## Aide

| Problème | Que faire |
|---|---|
| Mot de passe oublié | [Ne jamais perdre l'accès](#ne-jamais-perdre-laccès) |
| Tout est perdu, et pas d'adresse e-mail | Personne ne peut ouvrir vos messages. Demandez un nouveau compte |
| Je ne trouve pas une personne ou un canal | Vous êtes peut-être un *nouveau membre*. Demandez à votre administration |
| *Cet appareil n'a pas encore la clé* | Attendez qu'un autre membre soit en ligne. Cela se fait tout seul |
| *Écrit avant votre arrivée* | Vous ne pouvez pas lire cela ; c'est voulu |
| *Relay est ouvert dans un autre onglet* | Un seul onglet peut utiliser les clés. Choisissez *Utiliser ici* |
| Téléphone avec le second facteur perdu | Votre administration peut le retirer |
| Pas de nouvelles quand Relay est fermé | Activez les notifications par e-mail |

### Le bot d'accueil

Si votre serveur en a un, une conversation avec le *Bot d'accueil* est ouverte quand vous arrivez pour la première fois. Il montre un message de votre administration et répond à des questions avec ce manuel. C'est un programme sans intelligence artificielle : il cherche vos mots dans le manuel et montre la partie qui convient. Écrivez quelques mots, par exemple `mot de passe oublié`, ou utilisez une commande :

| Commande | Ce que vous obtenez |
|---|---|
| `/start` | Les premiers pas |
| `/guide` | Tous les sujets. `/guide 3` montre le troisième, `/guide recherche` celui de ce nom |
| `/ask` et une question | Une réponse. Cela fonctionne aussi sans `/ask` |
| `/card` | Votre carte. En dessous, dans le même message, vous pouvez écrire des lignes à modifier, par exemple `Ville: Paris`. `/card publish` la publie, `/card hide` la retire, `/card delete` la supprime, `/card help` explique tout |
| `/cards` et des mots | Les personnes dont les cartes correspondent, par exemple `/cards échecs` |
| `/welcome` | Le message d'accueil encore une fois |

La conversation est une *Carte postale* : l'exploitant du serveur peut donc la lire. Personne d'autre n'y participe. *Supprimer définitivement* dans ses détails l'efface. *Demander au bot d'accueil* dans votre liste ou dans l'aide (`/help`) l'ouvre de nouveau.

## Vos données

Sous *Paramètres → Vos données*, vous pouvez télécharger tout ce que le serveur enregistre sur vous et effacer votre compte. L'effacement est irréversible.
