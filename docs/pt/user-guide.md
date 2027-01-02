# Usar o Relay

[Dansk](../da/user-guide.md) · [Deutsch](../de/benutzerhandbuch.md) · [English](../user-guide.md) · [Español](../es/user-guide.md) · [Français](../fr/user-guide.md) · [Italiano](../it/user-guide.md) · [Nederlands](../nl/user-guide.md) · [Polski](../pl/user-guide.md)

O Relay serve para escrever a colegas e parceiros. Precisa do endereço do seu servidor e, normalmente, de um convite da sua administração.

## Criar a sua conta

1. Abra a ligação do convite. Alguns servidores permitem criar uma conta sem ela.
2. Escreva o seu nome, um nome de utilizador e uma palavra-passe com pelo menos 12 caracteres. Quatro palavras ao acaso são seguras e fáceis de lembrar.
3. **Anote o código de recuperação.** Se se esquecer da palavra-passe, este código volta a abrir as suas mensagens. Guarde-o como uma chave suplente, em papel e não como fotografia.
4. Escolha *Começar a conversar*. Em alguns servidores, o [bot de boas-vindas](#o-bot-de-boas-vindas) cumprimenta-o.

**Sem convite**, talvez comece como *novo membro*. Encontra então apenas os canais abertos a novas pessoas, até a sua administração lhe dar mais acesso.

A sua organização pode perguntar se lhe é permitido restaurar a sua conta. Pode dizer que não. Se disser que sim, vários administradores em conjunto poderiam ler as suas mensagens, e um aviso lembra-o disso. Pode mudar de ideias a qualquer momento em *Definições → Início de sessão e segurança*.

## Iniciar sessão

A aplicação instalada pode memorizar o servidor e o seu nome e, se quiser, também a palavra-passe. Guarda-a no local protegido do seu sistema, por exemplo o Gestor de Credenciais do Windows. Num navegador, é o próprio navegador que se oferece para a memorizar. Não use isto num computador partilhado.

Normalmente a sessão continua iniciada, por isso raramente vê esta página.

## Língua e cores

O Relay fala alemão, dinamarquês, espanhol, francês, inglês, italiano, neerlandês, polaco e português. Começa na língua do seu dispositivo. Escolha outra por baixo dos campos de início de sessão ou em *Definições → Aspeto*. Aí escolhe também cores claras ou escuras. A sua escolha vale para todos os seus dispositivos e para os e-mails do Relay.

## Escrever

* **A alguém:** *Nova mensagem*, escreva um nome, *Começar conversa*. Para pessoas de outro servidor, escreva o endereço completo, por exemplo `@kim:chat.example.org`.
* **Num canal:** escolha-o à esquerda, ou *Procurar canais*. Aí encontra os canais em que está e aqueles em que pode entrar. Os outros canais privados não aparecem; peça a um membro que o adicione.
* Enter envia, Shift+Enter começa uma nova linha. Num telemóvel, Enter começa uma nova linha e o botão envia.
* Em cada mensagem pode responder, reagir, editar e eliminar. Eliminar apaga-a para todos.

Quando abre uma conversa, uma linha com **Novas mensagens** mostra onde parou de ler, e cada mensagem nova tem uma marca. O Relay começa aí, não no fim.

### Tópicos

Se alguém respondeu a uma mensagem, uma linha por baixo diz quantas respostas há. Escolha-a para ver a mensagem com todas as respostas ao lado da conversa e para escrever outra. Numa resposta, *•••* e *Mostrar tópico* levam ao mesmo lugar.

### Adicionar pessoas

O botão com a pessoa e o sinal mais, por cima de uma conversa, adiciona pessoas. Numa conversa privada, escolhe:

* **Começar uma nova conversa com todos:** não veem nada do que foi escrito até agora.
* **Adicioná-las a esta conversa:** podem ler tudo o que foi escrito antes. Funciona até 10 pessoas.

Às pessoas com quem não tem nenhuma equipa ou canal em comum é perguntado primeiro. Até aceitarem, aparecem nos detalhes com a nota *pedido enviado*.

### Formato, emojis, menções e comandos

Os botões por baixo do campo da mensagem fazem tudo isto por si. Ou escreva os sinais:

| Quer | Botão | Ou escreva |
|---|---|---|
| **Negrito** | B | `**texto**`, ou Ctrl+B |
| *Itálico* | I | `*texto*`, ou Ctrl+I |
| Título, subtítulo | H grande, H pequeno | `# texto`, `## texto` |
| Lista com marcas | • | `- texto`. Shift+Enter começa a entrada seguinte, duas vezes termina a lista |
| Lista numerada | 1. | `1. texto` |
| Código | | `` ` `` antes e depois do texto, ou três destes sinais à volta de várias linhas |
| Emoji | a cara | `:` e o início de uma palavra, por exemplo `:coração` |
| Mencionar alguém | @ | `@` e o início de um nome |
| Ajuda | ? | `/help` |

Num Mac, use ⌘ em vez de Ctrl. A tecla Tab aceita a primeira sugestão.

* **Uma menção** como `@anna` funciona para membros da conversa. A Anna vê a mensagem assinalada e um @ ao lado do número de novas mensagens.
* **Reaja** a uma mensagem com •••. O **+** aí oferece todos os emojis.
* **Os comandos** começam com `/` no início de uma mensagem. `/help` funciona em todo o lado e não é enviado. Outros vêm de plugins, por exemplo `/poll`, ou do [bot de boas-vindas](#o-bot-de-boas-vindas). Só funcionam em postais, porque o servidor não consegue ler as cartas. `/help` mostra os que o seu servidor tem.
* **Os bots** são membros com o sinal *Bot*. Escreva-lhes como a uma pessoa: mencione-os ou comece uma conversa.

Se não foi possível enviar uma mensagem, ela diz *Não enviada* e tem um botão para tentar de novo. Mantenha o Relay aberto até tudo estar enviado.

## Quem pode ler isto?

O sinal ao lado do título diz-lhe:

| Sinal | Significado | Bom para |
|---|---|---|
| **Postal** | Quem gere o servidor pode lê-lo | Avisos, tudo o que pode ser público na sua organização |
| **Carta** | Só os membros podem ler. Os novos membros veem as mensagens anteriores | O trabalho do dia a dia |
| **Carta lacrada** | Só os membros. Sem convidados, bots ou outros servidores, e os novos membros não veem nada de antes | Pessoal, contratos, saúde |

As mensagens entre pessoas são sempre cartas. O nível de um canal nunca pode ser alterado.

**Se o Relay o avisar** por cima do campo de texto de que pode ler alguém que não foi adicionado por ninguém que conheça, nada é enviado até verificar. Pergunte por telefone. Se a pessoa deve estar aqui, escolha *Devem estar aqui*. Caso contrário, avise o seu administrador. Se a cifragem de um canal estiver danificada, um administrador do canal pode configurá-la de novo. As mensagens anteriores continuam legíveis.

**Todos veem o mesmo?** Cada mensagem de uma carta diz, assinada por quem a envia, o que essa pessoa tinha visto antes. Se não bater certo, o Relay marca o lugar e avisa-o por cima do campo de texto: falta algo, a ordem foi alterada, ou outros veem uma conversa diferente. Nada é bloqueado. Abra os detalhes, escolha *Todos veem o mesmo?* e compare o número com os outros por telefone. Se for diferente, avise o seu administrador. Depois escolha *Já verifiquei*; a marca na conversa fica. A falta da mensagem mais recente só se nota quando alguém volta a escrever.

Se uma mensagem desapareceu, o Relay diz porquê: quem a eliminou, que expirou, ou que ninguém assinou a eliminação. Este último caso também pode vir de uma versão mais antiga da aplicação. Se o relógio do remetente disser outra coisa que o servidor, são mostradas as duas horas.

**Chaves só nos dispositivos:** ao criar uma *Carta lacrada*, pode escolher *Guardar as chaves só nos dispositivos*. Um dispositivo novo não mostra então nada de antes, e quem perder todos os dispositivos deixa de poder ler as mensagens. Para isso, todos no canal precisam de uma aplicação atualizada.

## Imagens, vídeos e ficheiros PDF

*Adicionar ficheiro*, ou cole uma imagem. Descreva as imagens, por favor, para as pessoas que não as podem ver.

As imagens, os vídeos e os PDF aparecem em pequeno na mensagem. **Clique num para o ver em grande.** Pode continuar a escrever enquanto a janela está aberta.

* **Mova-a** pela barra de título, **redimensione-a** em cada margem e canto. Os botões **−**, **+**, **⇄** (outro lado) e **⤢** (ecrã inteiro) fazem o mesmo sem arrastar.
* **Desloque**, ou use as setas, para passar à imagem, ao vídeo ou à página seguinte. Percorre tudo o que está carregado na conversa.
* **Escape** fecha-a.

Os ficheiros grandes só são carregados quando os abre, tal como todos os ficheiros de pessoas que não conhece bem. Antes de enviar, o Relay remove o local, a hora e o dispositivo de fotografias, filmes e ficheiros PDF. Por baixo do ficheiro pode escolher enviar o original. Ambas as coisas se mudam em *Definições → Proteção de dados*.

## A sua lista

Só você vê como a sua lista está organizada, e ela é igual em todos os seus dispositivos.

* **Últimas por ler:** o que é novo está em cima. *Organizar esta lista* define quantas: 5, 10 ou nenhuma.
* **Favoritos:** a estrela por cima de uma conversa.
* **Categorias** suas, para pessoas e canais: nos detalhes de uma conversa, em *Na minha lista*. *Organizar esta lista* muda-lhes o nome e a ordem. Um favorito com categoria está nos dois lugares.
* **Recolher um grupo:** clique no título, por exemplo *Favoritos*, *Canais*, *Pessoas* ou uma categoria. A seta aponta para baixo enquanto o grupo está aberto e para cima quando está recolhido. Um grupo recolhido continua a mostrar a conversa aberta.
* **O número amarelo** num canal ou numa pessoa diz quantas mensagens não leu; até lá, o nome está a negrito. Com *@*, alguém o mencionou. O título de um grupo recolhido mostra a soma de tudo o que contém.
* **O menu •••** à direita de cada canal e pessoa reúne o mais importante: informações, marcar como lida, favorito, categoria, notificações, adicionar pessoas, arquivar e sair. Aparece quando o rato está sobre a entrada; nos telemóveis está sempre lá. Com o teclado, chegue a ele com Tab e mova-se dentro com as setas.
* **Arquivar:** *Mover para o meu arquivo* arruma uma conversa, só para si. Uma conversa privada volta quando alguém escreve. Um administrador de um canal também o pode fechar para todos.

*Arquivo*, na lista, mostra o que lá está. Pode abrir, trazer de volta, guardar ou **eliminar para sempre**. Eliminar uma conversa privada significa que sai dela; os outros mantêm a sua parte. Eliminar um canal apaga-o para todos e em todos os servidores, e só os administradores do canal o podem fazer.

**Guardar uma cópia de segurança** escreve uma conversa num ficheiro ZIP, se quiser com todas as imagens e ficheiros. Abre em qualquer navegador, sem o Relay. O ficheiro não está encriptado, por isso guarde-o num lugar seguro.

## A sua imagem

Sem imagem, o Relay mostra as suas iniciais. Em *Definições → Perfil* pode usar uma fotografia ou escolher uma das caras desenhadas. Os outros só a veem se tiverem uma equipa ou um canal em comum consigo; pode mudar isso em *Definições → Proteção de dados*. Não é encriptada de ponta a ponta.

## O seu cartão

Com um cartão, apresenta-se: o que faz, onde trabalha e como o contactar. É você quem decide se tem um e o que ele diz.

* **Escreva-o** em *Definições → O meu cartão*. Tudo é facultativo: uma frase, pronomes, cargo, departamento, organização, cidade e país, línguas, competências, interesses, para que está disponível, algumas linhas sobre si, e endereços de e-mail, números de telefone e sites. *Privado* junto a um contacto diz que não é de trabalho. Os outros veem-no na mesma.
* **Publique-o:** *Publicar* mostra o cartão no canal *Community*. *Guardar como rascunho* mantém-no só para si.
* **Altere-o** no mesmo lugar, quando quiser. Um cartão publicado muda logo para todos.
* **Retirar:** o cartão sai de *Community* e volta a ser um rascunho.
* **Eliminar o cartão** apaga-o de vez.

O [bot de boas-vindas](#o-bot-de-boas-vindas) também faz tudo isto. Escreva-lhe `/card`.

### Community

O canal *Community* reúne os cartões publicados. Procure neles, ou filtre por organização, lugar, competência ou interesse, língua e disponibilidade. Escolha um nome para ver o cartão inteiro.

Também vê o cartão de alguém quando clica na imagem ou no nome, numa mensagem ou na lista de membros. *Guardar como vCard* coloca-o na sua lista de contactos, com qualquer programa que leia vCards.

Todos os membros do seu servidor veem os cartões. Os convidados, os novos membros e os outros servidores não, mas os convidados e os novos membros podem publicar o seu. Os cartões são postais: quem gere o servidor pode lê-los. Um administrador pode retirar um cartão de *Community*; nesse caso, mantém-no como rascunho.

## Canais e equipas

*Novo canal* pergunta até que ponto é reservado e quem o pode encontrar. Como administrador de um canal, pode adicionar e remover pessoas e decidir durante quanto tempo as mensagens são guardadas. Quando alguém é removido, as chaves mudam de imediato.

Se *Podem participar pessoas de servidores ligados* estiver ativo, há também cópias das mensagens nos servidores delas. Os detalhes mostram em quais.

**Canais de outros servidores:** *Procurar canais* procura também nos servidores ligados e indica o servidor junto a cada resultado. Um canal pode ser encontrado lá se for um postal, se todos puderem entrar e se puderem participar pessoas de servidores ligados. Um administrador do canal pode ativar este último ponto mais tarde, nos detalhes, em *Nome e conservação*.

**Grupos:** se a sua organização os usa, pode deixar entrar um grupo inteiro no seu canal, nos detalhes. Quem entrar mais tarde no grupo também entra. Nos canais encriptados, o Relay pede-lhe primeiro que confirme as novas pessoas, para que ninguém entre sem se notar.

## Notificações

*Definições → Notificações* decide para todas as conversas, e os detalhes de uma conversa só para essa.

* **Nos seus dispositivos:** de imediato, a cada hora, dia ou semana, ou nunca. Funciona enquanto o Relay está aberto, também em segundo plano. O navegador pede-lhe autorização primeiro.
* **Por e-mail:** as mesmas opções. Escreva primeiro o seu endereço em *Endereço de e-mail* e confirme-o com um código. Só recebe um e-mail sobre mensagens que não leu.

Uma notificação diz onde há novidades e quantas, nunca o que foi escrito.

Em telemóveis e tablets, a aplicação ainda não o pode avisar. Use aí o e-mail.

## Pesquisa

A pesquisa percorre todas as suas conversas. As mensagens encriptadas são pesquisadas no seu dispositivo, por isso a primeira vez pode demorar um pouco. *Pesquisar também no arquivo* inclui o que você ou outros arquivaram. Nos *postais*, o servidor também procura e fica assim a saber as palavras. Pode desligar isso em *Definições → Proteção de dados*.

## Outro dispositivo

Use o Relay em quantos dispositivos quiser, ao mesmo tempo: computadores com Windows, macOS e Linux, telemóveis, tablets e navegadores. Abra-o lá e inicie sessão. As suas conversas e o histórico aparecem sozinhos, e os seus dispositivos mantêm-se atualizados entre si: o que leu, favoritos, categorias, arquivo, imagem, cores, língua e os números de segurança que comparou. Em *Definições → Os seus dispositivos* pode terminar a sessão de um dispositivo perdido.

**Se foi roubado**, terminar a sessão não chega, porque o ladrão pode ter as suas chaves. Escolha *Um dispositivo foi roubado* no mesmo sítio. Precisa do código de recuperação ou de um ficheiro de chave, e escolhe uma nova palavra-passe. A sua conta recomeça então com chaves novas: a palavra-passe, o código e o ficheiro de chave antigos deixam de valer. As suas mensagens ficam neste dispositivo. Aos seus contactos é perguntado uma vez se é mesmo você, por isso telefone-lhes.

## Nunca perder o acesso

As suas mensagens estão fechadas com a sua palavra-passe. Não as podemos abrir por si, por isso guarde **pelo menos duas** destas chaves:

| Chave | Bom saber |
|---|---|
| **Código de recuperação** | Em papel. Um novo substitui o antigo |
| **Ficheiro de chave** | *Definições → Início de sessão e segurança → Guardar ficheiro de chave.* Coloque-o numa pen USB num lugar seguro, não junto do computador. Uma frase secreta protege-o se alguém o encontrar. Um novo ficheiro substitui o antigo |
| **Chave de acesso (passkey)** | Só no navegador |
| **Um dispositivo com sessão iniciada** | Permite-lhe escolher uma nova palavra-passe com um código por e-mail |

**Para recuperar uma chave** depois de um problema, abra o Relay, escolha *Esqueceu-se da palavra-passe?* e depois *Usar código de recuperação* ou *Usar ficheiro de chave*. Está tudo lá outra vez.

**Se todas se perderam** e confirmou um endereço de e-mail, escolha *Recomeçar com um e-mail*. Mantém a conta e os canais, mas começa com novas chaves: as mensagens encriptadas anteriores continuam fechadas. Os outros membros veem que a sua chave mudou e têm de o deixar entrar de novo. Se mais tarde encontrar a palavra-passe antiga, o código ou o ficheiro de chave, *Definições → Mensagens de antes do seu recomeço* abre-as.

## Mais segurança

Em *Definições → Início de sessão e segurança*:

* **Chave de acesso (passkey):** inicie sessão com a impressão digital, o rosto ou uma chave de segurança. Alguns navegadores e dispositivos não a suportam para contas encriptadas, e as aplicações instaladas ainda não.
* **Segundo fator:** um código de uma aplicação no seu telemóvel, além da palavra-passe.
* **Bloqueio da aplicação:** um código curto para este dispositivo, em *Definições → Proteção de dados*. Mantém os outros de fora se deixar o dispositivo desbloqueado. Se o esquecer, termine a sessão e volte a iniciá-la.

Se alguém mudar a sua palavra-passe ou iniciar sessão num novo dispositivo, todos os seus dispositivos lho dizem, e recebe um e-mail se tiver indicado um endereço. Se não foi você, escolha *Não fui eu*.

**É mesmo a pessoa certa?** Abra uma pessoa e compare com ela o número de segurança por telefone. Se os números forem iguais, ninguém está a escutar. Se o Relay avisar que uma chave mudou, pergunte à pessoa por telefone antes de continuar.

A página web vem do seu servidor. Se tiver de se proteger de quem gere o servidor, use a aplicação instalada.

## Pessoas desconhecidas

**Pedidos:** quem não tem nenhuma equipa ou canal em comum consigo não lhe pode simplesmente escrever. Essa pessoa aparece em *Pedidos*, no topo da sua lista, com o nome, o servidor e uma breve apresentação. Não fica a saber se a viu. Aceite, recuse, bloqueie ou denuncie. Quando escreve a alguém pela primeira vez, pode apresentar-se da mesma forma. Quem gere os servidores pode ler esta apresentação.

**Bloquear:** no menu *•••* de uma conversa privada e em cada pessoa. Quem está bloqueado não lhe pode escrever nem adicioná-lo em lado nenhum, e não fica a saber. Nos canais comuns, as mensagens dessa pessoa ficam ocultas. Também pode bloquear um servidor inteiro. A lista está em *Definições → Proteção de dados*.

**Denunciar:** informa a administração do seu servidor sobre uma pessoa. É você que escolhe que mensagens ela pode ver.

### Reconhecer burlas

Os burlões fazem muitas vezes o mesmo:

* Apressam-no ou pedem segredo.
* Pedem dinheiro, cartões-presente ou criptomoedas, muitas vezes com uma história triste ou empolgante.
* Pedem um código ou uma palavra-passe. Ninguém honesto precisa disso.
* Escrevem com o nome de alguém que conhece, a partir de uma conta nova ou de outro servidor.
* Querem continuar depressa noutra aplicação.

**O que ajuda:** Telefone à pessoa para um número que já tenha. Bloqueie e denuncie quem mente. Se já pagou, telefone de imediato ao seu banco e à polícia.

Se uma mensagem de alguém novo se parecer com isto, o Relay avisa-o. É o seu dispositivo que o nota e nada é enviado.

## Acessibilidade

O Relay funciona com teclado e leitores de ecrã, em cores claras e escuras e com texto a 200 por cento. Tab leva de área em área, e o primeiro Tab oferece *Ir para as mensagens*. Nas listas, use as setas. As novas mensagens são lidas em voz alta. O tamanho do texto, o contraste e o movimento reduzido seguem o seu dispositivo. Por favor, fale das barreiras à sua administração.

## Definições

*Definições*, no fundo da lista, tem oito áreas. Nos computadores, os nomes estão à esquerda; nos telemóveis, estão atrás do botão ☰ em cima.

| Área | O que faz aí |
|---|---|
| Perfil | A sua imagem e o seu nome, o seu endereço para pessoas de outros servidores, terminar sessão |
| O meu cartão | Apresentar-se aos outros |
| Aspeto | Língua e cores |
| Notificações | Nos seus dispositivos e por e-mail, o seu endereço de e-mail |
| Proteção de dados | Quem lhe pode escrever, o que os outros e o servidor ficam a saber, bloqueio da aplicação, o que é guardado |
| Início de sessão e segurança | Palavra-passe, segundo fator, chave de acesso, código de recuperação, ficheiro de chave |
| Os seus dispositivos | Ver onde tem sessão iniciada e terminar a de um dispositivo |
| Os seus dados | Descarregar tudo, apagar a sua conta |

## Ajuda

| Problema | O que fazer |
|---|---|
| Palavra-passe esquecida | [Nunca perder o acesso](#nunca-perder-o-acesso) |
| Tudo perdido e sem endereço de e-mail | Ninguém pode abrir as suas mensagens. Peça uma nova conta |
| Não encontro uma pessoa ou um canal | Talvez seja um *novo membro*. Pergunte à sua administração |
| *Este dispositivo ainda não tem a chave* | Espere até outro membro estar ligado. Acontece sozinho |
| *Escrita antes da sua entrada* | Não pode ler isto; é propositado |
| *O Relay está aberto noutro separador* | Só um separador pode usar as chaves. Escolha *Usar aqui* |
| Telemóvel com o segundo fator perdido | A sua administração pode removê-lo |
| Sem novidades quando o Relay está fechado | Ative as notificações por e-mail |

### O bot de boas-vindas

Se o seu servidor tiver um, está aberta uma conversa com o *Bot de boas-vindas* quando entra pela primeira vez. Mostra uma mensagem da sua administração e responde a perguntas com este manual. É um programa sem inteligência artificial: procura as suas palavras no manual e mostra a parte que corresponde. Escreva algumas palavras, por exemplo `palavra-passe esquecida`, ou use um comando:

| Comando | O que obtém |
|---|---|
| `/start` | Os primeiros passos |
| `/guide` | Todos os temas. `/guide 3` mostra o terceiro, `/guide pesquisa` o que tem este nome |
| `/ask` e uma pergunta | Uma resposta. Também funciona sem `/ask` |
| `/card` | O seu cartão. Por baixo, na mesma mensagem, pode escrever linhas a alterar, por exemplo `Cidade: Porto`. `/card publish` publica-o, `/card hide` retira-o, `/card delete` elimina-o, `/card help` explica tudo |
| `/cards` e palavras | Pessoas cujos cartões correspondem, por exemplo `/cards xadrez` |
| `/welcome` | A mensagem de boas-vindas outra vez |

A conversa é um *Postal*, por isso quem gere o servidor pode lê-la. Não há mais ninguém nela. *Eliminar para sempre*, nos detalhes, apaga-a. *Perguntar ao bot de boas-vindas*, na sua lista ou na ajuda (`/help`), abre-a de novo.

## Os seus dados

Em *Definições → Os seus dados* pode descarregar tudo o que o servidor guarda sobre si e apagar a sua conta. Apagar não pode ser anulado.
