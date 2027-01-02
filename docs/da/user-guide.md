# Brug Relay

[Deutsch](../de/benutzerhandbuch.md) · [English](../user-guide.md) · [Español](../es/user-guide.md) · [Français](../fr/user-guide.md) · [Italiano](../it/user-guide.md) · [Nederlands](../nl/user-guide.md) · [Polski](../pl/user-guide.md) · [Português](../pt/user-guide.md)

Med Relay skriver du til kolleger og partnere. Du skal bruge adressen på din server og som regel en invitation fra din administrator.

## Opret din konto

1. Åbn linket i invitationen. På nogle servere kan du oprette en konto uden.
2. Skriv dit navn, et brugernavn og en adgangskode på mindst 12 tegn. Fire tilfældige ord er stærke og lette at huske.
3. **Skriv gendannelseskoden ned.** Hvis du glemmer din adgangskode, åbner koden dine beskeder igen. Gem den som en ekstra nøgle, på papir og ikke som et foto.
4. Vælg *Begynd at chatte*. På nogle servere hilser [velkomstbotten](#velkomstbotten) på dig.

**Uden en invitation** begynder du måske som *nyt medlem*. Så finder du kun de kanaler, der er åbne for nye, indtil din administrator giver dig mere adgang.

Din organisation spørger måske, om den må gendanne din konto. Du kan sige nej. Siger du ja, kan flere administratorer sammen læse dine beskeder, og en meddelelse minder dig om det. Du kan altid ombestemme dig under *Indstillinger → Login og sikkerhed*.

## Log ind

Den installerede app kan huske serveren og dit navn og, hvis du vil, også adgangskoden. Den gemmes et beskyttet sted i dit system, for eksempel Legitimationsstyring i Windows. I en browser tilbyder browseren selv at huske den. Brug det ikke på en computer, du deler med andre.

Som regel forbliver du logget ind, så du ser sjældent denne side.

## Sprog og farver

Relay taler dansk, engelsk, fransk, hollandsk, italiensk, polsk, portugisisk, spansk og tysk. Det begynder på din enheds sprog. Vælg et andet under felterne til login eller under *Indstillinger → Visning*. Der vælger du også lyse eller mørke farver. Dit valg gælder på alle dine enheder og for e-mails fra Relay.

## Skriv

* **Til nogen:** *Ny besked*, skriv et navn, *Start samtale*. Til personer på en anden server skriver du hele adressen, for eksempel `@kim:chat.example.org`.
* **I en kanal:** vælg den til venstre, eller *Find kanaler*. Der finder du de kanaler, du er i, og dem, du kan deltage i. Andre private kanaler vises ikke; bed et medlem om at tilføje dig.
* Enter sender, Skift+Enter begynder en ny linje. På en telefon begynder Enter en ny linje, og knappen sender.
* Ved hver besked kan du svare, reagere, redigere og slette. Sletning fjerner den for alle.

Når du åbner en samtale, viser en linje med **Nye beskeder**, hvor langt du var nået, og hver ny besked har et mærke. Relay begynder der, ikke til sidst.

### Tråde

Hvis nogen har svaret på en besked, står der under den, hvor mange svar der er. Vælg linjen for at se beskeden med alle svar ved siden af samtalen og for at skrive et til. Ved et svar fører *•••* og *Vis tråd* til samme sted.

### Tilføj personer

Knappen med personen og plusset over en samtale tilføjer personer. I en privat samtale vælger du:

* **Start en ny samtale med alle:** de ser intet af det, der er skrevet indtil nu.
* **Tilføj dem til denne samtale:** de kan læse alt, hvad der er skrevet før. Det virker med op til 10 personer.

Personer, som du hverken har team eller kanal til fælles med, bliver spurgt først. Indtil de godkender, står de i detaljerne med noten *er spurgt*.

### Format, emojier, omtaler og kommandoer

Knapperne under beskedfeltet gør alt dette for dig. Eller skriv selv tegnene:

| Du vil have | Knap | Eller skriv |
|---|---|---|
| **Fed** | B | `**tekst**`, eller Ctrl+B |
| *Kursiv* | I | `*tekst*`, eller Ctrl+I |
| Overskrift, underoverskrift | stort H, lille H | `# tekst`, `## tekst` |
| Punktliste | • | `- tekst`. Skift+Enter begynder næste punkt, to gange slutter listen |
| Nummereret liste | 1. | `1. tekst` |
| Kode | | `` ` `` før og efter teksten, eller tre af disse tegn omkring flere linjer |
| Emoji | ansigtet | `:` og begyndelsen af et ord, for eksempel `:hjerte` |
| Omtale nogen | @ | `@` og begyndelsen af et navn |
| Hjælp | ? | `/help` |

På en Mac bruger du ⌘ i stedet for Ctrl. Tab-tasten tager det første forslag.

* **En omtale** som `@anna` virker for medlemmer af samtalen. Anna ser beskeden markeret og et @ ved siden af antallet af nye beskeder.
* **Reagér** på en besked med •••. Der giver **+** alle emojier.
* **Kommandoer** begynder med `/` først i en besked. `/help` virker overalt og sendes ikke. Andre kommer fra plugins, for eksempel `/poll`, eller fra [velkomstbotten](#velkomstbotten). De virker kun i postkort, fordi serveren ikke kan læse breve. `/help` viser, hvilke din server har.
* **Botter** er medlemmer med mærket *Bot*. Skriv til dem som til et menneske: omtal dem, eller start en samtale.

Hvis en besked ikke kunne sendes, står der *Ikke sendt* med en knap til at prøve igen. Hold Relay åben, til alt er sendt.

## Hvem kan læse det?

Tegnet ved siden af titlen fortæller dig det:

| Tegn | Betydning | God til |
|---|---|---|
| **Postkort** | Den, der driver serveren, kan læse det | Meddelelser, alt hvad der må være offentligt i din organisation |
| **Brev** | Kun medlemmer kan læse det. Nye medlemmer ser tidligere beskeder | Det daglige arbejde |
| **Forseglet brev** | Kun medlemmer. Ingen gæster, botter eller andre servere, og nye medlemmer ser intet fra før | Personale, kontrakter, helbred |

Beskeder mellem mennesker er altid breve. En kanals niveau kan aldrig ændres.

**Hvis Relay advarer dig** over tekstfeltet om, at nogen kan læse med, som ingen, du kender, har tilføjet, bliver intet sendt, før du har undersøgt det. Spørg i telefonen. Hører personen til her, så vælg *De hører til her*. Hvis ikke, så sig det til din administrator. Er krypteringen af en kanal beskadiget, kan en administrator af kanalen sætte den op på ny. Tidligere beskeder kan stadig læses.

**Ser alle det samme?** Hver besked i et brev siger, underskrevet af afsenderen, hvad afsenderen havde set før. Passer det ikke sammen, markerer Relay stedet og advarer dig over tekstfeltet: noget mangler, rækkefølgen er ændret, eller andre ser en anden samtale. Intet bliver spærret. Åbn detaljerne, vælg *Ser alle det samme?*, og sammenlign nummeret med de andre over telefonen. Er det forskelligt, så sig det til din administrator. Vælg derefter *Jeg har kontrolleret det*; markeringen i samtalen bliver. At den allernyeste besked mangler, opdages først, når nogen skriver igen.

Er en besked væk, siger Relay hvorfor: hvem der slettede den, at den er udløbet, eller at ingen har underskrevet sletningen. Det sidste kan også komme fra en ældre version af appen. Siger afsenderens ur noget andet end serveren, vises begge tider.

**Nøgler kun på enhederne:** Når du opretter et *Forseglet brev*, kan du vælge *Behold kun nøglerne på enhederne*. En ny enhed viser så intet fra før, og den, der mister alle enheder, kan ikke længere læse beskederne. Det kræver, at alle i kanalen har en opdateret app.

## Billeder, videoer og PDF-filer

*Tilføj fil*, eller indsæt et billede. Beskriv gerne billeder for dem, der ikke kan se dem.

Billeder, videoer og PDF-filer vises småt i beskeden. **Klik på et for at se det stort.** Du kan skrive videre, mens vinduet er åbent.

* **Flyt** det i titellinjen, **ændr størrelsen** i hver kant og hvert hjørne. Knapperne **−**, **+**, **⇄** (den anden side) og **⤢** (hele skærmen) gør det samme uden at trække.
* **Rul**, eller brug piletasterne, for at gå til næste billede, video eller side. Det fører gennem alt, hvad der er indlæst i samtalen.
* **Escape** lukker det.

Store filer indlæses først, når du åbner dem, og det samme gælder alle filer fra personer, du ikke kender godt. Før afsendelse fjerner Relay sted, tid og enhed fra fotos, film og PDF-filer. Under filen kan du vælge at sende originalen. Begge dele ændrer du under *Indstillinger → Databeskyttelse*.

## Din liste

Kun du ser, hvordan din liste er ordnet, og den er ens på alle dine enheder.

* **Seneste ulæste:** det nye står øverst. *Ordn denne liste* bestemmer hvor meget: 5, 10 eller intet.
* **Favoritter:** stjernen over en samtale.
* **Egne kategorier** til personer og kanaler: i en samtales detaljer under *I min liste*. *Ordn denne liste* omdøber og sorterer dem. En favorit med en kategori står begge steder.
* **Fold en gruppe sammen:** klik på overskriften, for eksempel *Favoritter*, *Kanaler*, *Personer* eller en kategori. Pilen peger ned, når gruppen er åben, og op, når den er foldet sammen. En sammenfoldet gruppe viser stadig den samtale, du har åben.
* **Det gule tal** ved en kanal eller person fortæller, hvor mange beskeder du ikke har læst; indtil da er navnet fedt. Med *@* har nogen omtalt dig. Overskriften på en sammenfoldet gruppe viser summen af alt i den.
* **Menuen •••** til højre for hver kanal og person samler det vigtigste: info, markér som læst, favorit, kategori, notifikationer, tilføj personer, arkivér og forlad. Den vises, når musen er over linjen; på telefoner er den der altid. Med tastaturet går du til den med Tab og bevæger dig i den med piletasterne.
* **Arkivér:** *Flyt til mit arkiv* lægger en samtale væk, kun for dig. En privat samtale kommer tilbage, når nogen skriver. En administrator af en kanal kan også lukke den for alle.

*Arkiv* i listen viser, hvad der er i det. Du kan åbne det, hente det tilbage, gemme det eller **slette det for altid**. At slette en privat samtale betyder, at du forlader den; de andre beholder deres del. At slette en kanal fjerner den for alle og på alle servere, og det kan kun dens administratorer.

**Gem en sikkerhedskopi** skriver en samtale til en ZIP-fil, hvis du vil med alle billeder og filer. Den kan åbnes i enhver browser uden Relay. Filen er ikke krypteret, så gem den et sikkert sted.

## Dit billede

Uden et billede viser Relay dine initialer. Under *Indstillinger → Profil* kan du bruge et foto eller vælge et af de tegnede ansigter. Andre ser det kun, hvis I har et team eller en kanal til fælles; det ændrer du under *Indstillinger → Databeskyttelse*. Det er ikke end-to-end-krypteret.

## Dit kort

Med et kort præsenterer du dig: hvad du laver, hvor du arbejder, og hvordan man får fat i dig. Du bestemmer, om du vil have et, og hvad der står på det.

* **Skriv det** under *Indstillinger → Mit kort*. Alt er frivilligt: en sætning om dig, pronominer, stilling, afdeling, organisation, by og land, sprog, færdigheder, interesser, hvad du er åben for, et par linjer om dig samt e-mailadresser, telefonnumre og hjemmesider. *Privat* ved en kontakt siger, at den ikke er til arbejde. Andre ser den alligevel.
* **Offentliggør det:** *Offentliggør* viser kortet i kanalen *Community*. *Gem som kladde* beholder det kun hos dig.
* **Ret det** samme sted, når du vil. Et offentliggjort kort ændres straks for alle.
* **Træk tilbage:** kortet forlader *Community* og er igen en kladde.
* **Slet kortet** fjerner det for altid.

Alt dette kan [velkomstbotten](#velkomstbotten) også. Skriv `/card` til den.

### Community

Kanalen *Community* samler de offentliggjorte kort. Søg i dem, eller filtrér efter organisation, sted, færdighed eller interesse, sprog og hvad folk er åbne for. Vælg et navn for at se hele kortet.

Du ser også en persons kort, når du klikker på billedet eller navnet ved en besked eller i listen over medlemmer. *Gem som vCard* lægger det i din adressebog med ethvert program, der kan læse vCards.

Alle medlemmer af din server ser kortene. Gæster, nye medlemmer og andre servere gør ikke, men gæster og nye medlemmer må offentliggøre deres eget. Kort er postkort: den, der driver serveren, kan læse dem. En administrator kan tage et kort ud af *Community*; så beholder du det som kladde.

## Kanaler og team

*Ny kanal* spørger, hvor privat den er, og hvem der kan finde den. Som administrator af en kanal kan du tilføje og fjerne personer og bestemme, hvor længe beskeder gemmes. Når nogen fjernes, skifter nøglerne straks.

Hvis *Personer fra forbundne servere må deltage* er slået til, ligger der også kopier af beskederne på deres servere. Detaljerne viser hvilke.

**Kanaler på andre servere:** *Find kanaler* leder også på forbundne servere og nævner serveren ved hvert resultat. En kanal kan findes der, hvis den er et postkort, hvis alle må deltage, og hvis personer fra forbundne servere må være med. Det sidste kan en administrator af kanalen slå til senere, i detaljerne under *Navn og opbevaring*.

**Grupper:** hvis din organisation bruger dem, kan du lukke en hel gruppe ind i din kanal i dens detaljer. Den, der senere kommer med i gruppen, kommer også ind. I krypterede kanaler beder Relay dig først bekræfte nye personer, så ingen kommer ubemærket ind.

## Notifikationer

*Indstillinger → Notifikationer* bestemmer for alle samtaler, og en samtales detaljer kun for den ene.

* **På dine enheder:** straks, hver time, dag eller uge, eller aldrig. Det virker, mens Relay er åben, også i baggrunden. Din browser spørger først om lov.
* **Med e-mail:** de samme valg. Skriv først din adresse under *E-mailadresse*, og bekræft den med en kode. Du får kun e-mail om beskeder, du ikke har læst.

En notifikation siger, hvor der er nyt og hvor meget, aldrig hvad der er skrevet.

På telefoner og tablets kan appen endnu ikke give dig besked. Brug e-mail der.

## Søg

Søgningen går gennem alle dine samtaler. Krypterede beskeder gennemsøges på din enhed, så første gang kan tage lidt tid. *Søg også i arkivet* tager det med, som du eller andre har arkiveret. I *postkort* søger serveren også og får dermed ordene at vide. Under *Indstillinger → Databeskyttelse* slår du det fra.

## Endnu en enhed

Brug Relay på så mange enheder, du vil, på samme tid: computere med Windows, macOS og Linux, telefoner, tablets og browsere. Åbn det der, og log ind. Dine samtaler og deres historik kommer af sig selv, og dine enheder holder hinanden ajour: hvad du har læst, favoritter, kategorier, arkiv, billede, farver, sprog og hvis sikkerhedsnummer du har sammenlignet. Under *Indstillinger → Dine enheder* kan du logge en mistet enhed ud.

**Er den blevet stjålet**, er det ikke nok at logge den ud, for tyven har måske dine nøgler. Vælg *En enhed er blevet stjålet* samme sted. Du skal bruge din gendannelseskode eller en nøglefil og vælge en ny adgangskode. Din konto begynder så med nye nøgler: den gamle adgangskode, kode og nøglefil er intet værd længere. Dine beskeder bliver på denne enhed. Dine kontakter bliver spurgt én gang, om det virkelig er dig, så ring til dem.

## Mist aldrig adgangen

Dine beskeder er låst med din adgangskode. Vi kan ikke åbne dem for dig, så hav **mindst to** af disse nøgler:

| Nøgle | Godt at vide |
|---|---|
| **Gendannelseskode** | På papir. En ny erstatter den gamle |
| **Nøglefil** | *Indstillinger → Login og sikkerhed → Gem nøglefil.* Læg den på et USB-stik et sikkert sted, ikke samme sted som din computer. En adgangssætning beskytter den, hvis nogen finder den. En ny fil erstatter den gamle |
| **Adgangsnøgle (passkey)** | Kun i browseren |
| **En enhed, der er logget ind** | Lader dig vælge en ny adgangskode med en kode på e-mail |

**For at få en nøgle tilbage** efter et problem åbner du Relay, vælger *Glemt din adgangskode?* og derefter *Brug gendannelseskode* eller *Brug nøglefil*. Alt er der igen.

**Hvis alle er mistet**, og du har bekræftet en e-mailadresse, vælger du *Ny start med en e-mail*. Du beholder din konto og dine kanaler, men begynder med nye nøgler: tidligere krypterede beskeder forbliver låst. Andre medlemmer ser, at din nøgle er skiftet, og må lukke dig ind igen. Finder du senere den gamle adgangskode, koden eller nøglefilen, åbner *Indstillinger → Beskeder fra før din nye start* dem.

## Mere sikkerhed

Under *Indstillinger → Login og sikkerhed*:

* **Adgangsnøgle (passkey):** log ind med fingeraftryk, ansigt eller en sikkerhedsnøgle. Nogle browsere og enheder understøtter det ikke for krypterede konti, og de installerede apps gør det ikke endnu.
* **Anden faktor:** en kode fra en app på din telefon ud over adgangskoden.
* **App-lås:** en kort kode til denne enhed, under *Indstillinger → Databeskyttelse*. Den holder andre ude, hvis du lader enheden ligge åben. Har du glemt den, så log ud og ind igen.

Hvis nogen skifter din adgangskode eller logger ind på en ny enhed, fortæller alle dine enheder det, og du får en e-mail, hvis du har skrevet en adresse. Var det ikke dig, så vælg *Det var ikke mig*.

**Er det virkelig den rigtige?** Åbn en person, og sammenlign sikkerhedsnummeret over telefonen. Er numrene ens, lytter ingen med. Hvis Relay advarer om, at en nøgle er skiftet, så spørg personen over telefonen, før du fortsætter.

Websiden kommer fra din server. Hvis du skal beskytte dig mod den, der driver serveren, så brug den installerede app.

## Ukendte personer

**Anmodninger:** den, der hverken har team eller kanal til fælles med dig, kan ikke bare skrive til dig. Personen vises under *Anmodninger* øverst i din liste med navn, server og en kort præsentation. Vedkommende får ikke at vide, om du har set det. Godkend, afvis, bloker eller anmeld. Når du selv skriver til en ny person, kan du præsentere dig på samme måde. De, der driver serverne, kan læse præsentationen.

**Bloker:** i menuen *•••* ved en privat samtale og ved hver person. Den, du har blokeret, kan ikke skrive til dig eller tilføje dig nogen steder og får det ikke at vide. I fælles kanaler er beskederne skjult. Du kan også blokere en hel server. Listen er under *Indstillinger → Databeskyttelse*.

**Anmeld:** fortæller administratorerne af din server om en person. Du vælger, hvilke beskeder de får at se.

### Genkend svindel

Svindlere gør ofte det samme:

* De skynder på dig eller beder dig om at holde det hemmeligt.
* De beder om penge, gavekort eller kryptovaluta, ofte med en sørgelig eller spændende historie.
* De beder om en kode eller en adgangskode. Ingen ærlig person har brug for den.
* De skriver under navnet på en, du kender, fra en ny konto eller en anden server.
* De vil snart fortsætte i en anden app.

**Det hjælper:** Ring til personen på et nummer, du allerede har. Bloker og anmeld den, der lyver. Har du allerede betalt, så ring straks til din bank og til politiet.

Ligner en besked fra en ny person dette, advarer Relay dig. Det opdager din egen enhed, og intet bliver sendt.

## Tilgængelighed

Relay virker med tastatur og skærmlæsere, i lyse og mørke farver og med tekst på 200 procent. Tab går fra område til område, og det første Tab tilbyder *Gå til beskeder*. I lister bruger du piletasterne. Nye beskeder læses op. Tekststørrelse, kontrast og mindre bevægelse følger din enhed. Fortæl gerne din administrator om barrierer.

## Indstillinger

*Indstillinger* nederst i listen har otte områder. På computere står deres navne til venstre; på telefoner er de bag knappen ☰ øverst.

| Område | Hvad du gør der |
|---|---|
| Profil | Dit billede og navn, din adresse for personer på andre servere, log ud |
| Mit kort | Præsentér dig for de andre |
| Visning | Sprog og farver |
| Notifikationer | På dine enheder og med e-mail, din e-mailadresse |
| Databeskyttelse | Hvem der kan skrive til dig, hvad andre og serveren får at vide, app-lås, hvad der gemmes |
| Login og sikkerhed | Adgangskode, anden faktor, adgangsnøgle, gendannelseskode, nøglefil |
| Dine enheder | Se, hvor du er logget ind, og log en enhed ud |
| Dine data | Hent alt, slet din konto |

## Hjælp

| Problem | Hvad du gør |
|---|---|
| Glemt adgangskode | [Mist aldrig adgangen](#mist-aldrig-adgangen) |
| Alt er mistet, og ingen e-mailadresse | Ingen kan åbne dine beskeder. Bed om en ny konto |
| Jeg kan ikke finde en person eller kanal | Måske er du et *nyt medlem*. Spørg din administrator |
| *Denne enhed mangler stadig nøglen* | Vent, til et andet medlem er online. Det går af sig selv |
| *Skrevet, før du kom med* | Du kan ikke læse det; sådan er det meningen |
| *Relay er åben i en anden fane* | Kun én fane kan bruge nøglerne. Vælg *Brug her* |
| Telefonen med den anden faktor er væk | Din administrator kan fjerne den |
| Intet nyt, når Relay er lukket | Slå notifikationer med e-mail til |

### Velkomstbotten

Hvis din server har en, er en samtale med *Velkomstbot* åben, når du kommer ind første gang. Den viser en besked fra din administrator og svarer på spørgsmål ud fra denne manual. Den er et program uden kunstig intelligens: den leder efter dine ord i manualen og viser den del, der passer. Skriv et par ord, for eksempel `glemt adgangskode`, eller brug en kommando:

| Kommando | Hvad du får |
|---|---|
| `/start` | De første skridt |
| `/guide` | Alle emner. `/guide 3` viser det tredje, `/guide søg` det med dette navn |
| `/ask` og et spørgsmål | Et svar. Det virker også uden `/ask` |
| `/card` | Dit kort. Nedenunder kan du i samme besked skrive linjer, der skal ændres, for eksempel `By: Aarhus`. `/card publish` offentliggør det, `/card hide` trækker det tilbage, `/card delete` sletter det, `/card help` forklarer alt |
| `/cards` og ord | Personer, hvis kort passer, for eksempel `/cards skak` |
| `/welcome` | Velkomstbeskeden igen |

Samtalen er et *Postkort*, så den, der driver serveren, kan læse den. Der er ingen andre i den. *Slet for altid* i dens detaljer fjerner den. *Spørg velkomstbotten* i din liste eller i hjælpen (`/help`) åbner den igen.

## Dine data

Under *Indstillinger → Dine data* kan du hente alt, hvad serveren gemmer om dig, og slette din konto. Sletning kan ikke fortrydes.
