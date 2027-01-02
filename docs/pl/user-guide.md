# Jak korzystać z Relay

[Dansk](../da/user-guide.md) · [Deutsch](../de/benutzerhandbuch.md) · [English](../user-guide.md) · [Español](../es/user-guide.md) · [Français](../fr/user-guide.md) · [Italiano](../it/user-guide.md) · [Nederlands](../nl/user-guide.md) · [Português](../pt/user-guide.md)

Relay służy do pisania do współpracowników i partnerów. Potrzebujesz adresu swojego serwera i zwykle zaproszenia od administracji.

## Utwórz konto

1. Otwórz link z zaproszenia. Na niektórych serwerach można utworzyć konto bez niego.
2. Wpisz imię i nazwisko, nazwę użytkownika i hasło, które ma co najmniej 12 znaków. Cztery przypadkowe słowa są bezpieczne i łatwe do zapamiętania.
3. **Zapisz kod odzyskiwania.** Jeśli zapomnisz hasła, ten kod znów otworzy twoje wiadomości. Przechowuj go jak zapasowy klucz, na papierze, a nie jako zdjęcie.
4. Wybierz *Zacznij rozmawiać*. Na niektórych serwerach wita cię [bot powitalny](#bot-powitalny).

**Bez zaproszenia** możesz zacząć jako *nowy członek*. Znajdziesz wtedy tylko kanały otwarte dla nowych osób, dopóki administracja nie da ci większego dostępu.

Twoja organizacja może zapytać, czy wolno jej przywrócić twoje konto. Możesz odmówić. Jeśli się zgodzisz, kilku administratorów wspólnie mogłoby przeczytać twoje wiadomości, a informacja będzie ci o tym przypominać. Zdanie możesz zmienić w każdej chwili w *Ustawienia → Logowanie i bezpieczeństwo*.

## Zaloguj się

Zainstalowana aplikacja może zapamiętać serwer i twoją nazwę, a jeśli chcesz, także hasło. Trzyma je w chronionym miejscu systemu, na przykład w Menedżerze poświadczeń Windows. W przeglądarce zapamiętanie proponuje sama przeglądarka. Nie używaj tego na wspólnym komputerze.

Zwykle sesja pozostaje otwarta, więc rzadko widzisz tę stronę.

## Język i kolory

Relay mówi po angielsku, duńsku, francusku, hiszpańsku, niderlandzku, niemiecku, polsku, portugalsku i włosku. Zaczyna w języku twojego urządzenia. Inny wybierzesz pod polami logowania albo w *Ustawienia → Wygląd*. Tam wybierzesz też jasne lub ciemne kolory. Wybór obowiązuje na wszystkich twoich urządzeniach i w e-mailach od Relay.

## Pisanie

* **Do kogoś:** *Nowa wiadomość*, wpisz imię, *Zacznij rozmowę*. Do osób na innym serwerze wpisz pełny adres, na przykład `@kim:chat.example.org`.
* **W kanale:** wybierz go po lewej albo *Znajdź kanały*. Zobaczysz tam kanały, w których jesteś, i te, do których możesz dołączyć. Inne prywatne kanały się nie pojawiają; poproś kogoś z członków, aby cię dodał.
* Enter wysyła, Shift+Enter zaczyna nowy wiersz. Na telefonie Enter zaczyna nowy wiersz, a wysyła przycisk.
* Na każdą wiadomość możesz odpowiedzieć i zareagować, a swoją edytować i usunąć. Usunięcie kasuje ją dla wszystkich.

Gdy otworzysz rozmowę, linia **Nowe wiadomości** pokazuje, dokąd udało ci się doczytać, a każda nowa wiadomość jest oznaczona. Relay zaczyna w tym miejscu, a nie na końcu.

### Wątki

Jeśli ktoś odpowiedział na wiadomość, wiersz pod nią mówi, ile jest odpowiedzi. Wybierz go, aby zobaczyć wiadomość ze wszystkimi odpowiedziami obok rozmowy i napisać kolejną. Przy odpowiedzi *•••* i *Pokaż wątek* prowadzą w to samo miejsce.

### Dodawanie osób

Przycisk z osobą i plusem nad rozmową dodaje osoby. W prywatnej rozmowie wybierasz:

* **Zacznij nową rozmowę ze wszystkimi:** nie widzą niczego, co napisano do tej pory.
* **Dodaj do tej rozmowy:** mogą przeczytać wszystko, co napisano wcześniej. Działa to do 10 osób.

Osoby, z którymi nie masz wspólnego zespołu ani kanału, są najpierw pytane. Dopóki się nie zgodzą, widać je w szczegółach z adnotacją *zapytano*.

### Format, emoji, wzmianki i polecenia

Przyciski pod polem wiadomości robią to wszystko za ciebie. Możesz też wpisać znaki samodzielnie:

| Chcesz | Przycisk | Albo wpisz |
|---|---|---|
| **Pogrubienie** | B | `**tekst**` lub Ctrl+B |
| *Kursywa* | I | `*tekst*` lub Ctrl+I |
| Nagłówek, podtytuł | duże H, małe H | `# tekst`, `## tekst` |
| Lista punktowana | • | `- tekst`. Shift+Enter zaczyna następny punkt, dwa razy kończy listę |
| Lista numerowana | 1. | `1. tekst` |
| Kod | | `` ` `` przed tekstem i po nim albo trzy takie znaki wokół kilku wierszy |
| Emoji | twarz | `:` i początek słowa, na przykład `:serce` |
| Wzmianka o kimś | @ | `@` i początek imienia |
| Pomoc | ? | `/help` |

Na Macu użyj ⌘ zamiast Ctrl. Klawisz Tab wybiera pierwszą podpowiedź.

* **Wzmianka** taka jak `@anna` działa dla członków rozmowy. Anna widzi wyróżnioną wiadomość i znak @ przy liczbie nowych wiadomości.
* **Zareaguj** na wiadomość przez •••. **+** pokazuje tam wszystkie emoji.
* **Polecenia** zaczynają się od `/` na początku wiadomości. `/help` działa wszędzie i nie jest wysyłane. Inne pochodzą z wtyczek, na przykład `/poll`, albo od [bota powitalnego](#bot-powitalny). Działają tylko w pocztówkach, bo serwer nie może czytać listów. `/help` pokazuje, które ma twój serwer.
* **Boty** to członkowie ze znakiem *Bot*. Pisz do nich jak do osoby: wspomnij o nich albo zacznij rozmowę.

Jeśli wiadomości nie udało się wysłać, widać *Nie wysłano* i przycisk, aby spróbować ponownie. Nie zamykaj Relay, dopóki wszystko nie zostanie wysłane.

## Kto może to przeczytać?

Powie ci to znak obok tytułu:

| Znak | Znaczenie | Dobry do |
|---|---|---|
| **Pocztówka** | Operator serwera może ją przeczytać | Ogłoszenia i wszystko, co może być jawne w twojej organizacji |
| **List** | Czytać mogą tylko członkowie. Nowi członkowie widzą wcześniejsze wiadomości | Codzienna praca |
| **List zalakowany** | Tylko członkowie. Bez gości, botów i innych serwerów, a nowi członkowie nie widzą nic z wcześniejszych wiadomości | Kadry, umowy, zdrowie |

Wiadomości między osobami są zawsze listami. Poziomu kanału nigdy nie można zmienić.

**Jeśli Relay ostrzega** nad polem tekstowym, że może tu czytać ktoś, kogo nie dodał nikt, kogo znasz, nic nie jest wysyłane, dopóki tego nie sprawdzisz. Zapytaj przez telefon. Jeśli to miejsce tej osoby, wybierz *To ich miejsce*. Jeśli nie, powiadom administratora. Gdy szyfrowanie kanału jest uszkodzone, administrator kanału może skonfigurować je od nowa. Wcześniejsze wiadomości pozostają czytelne.

**Czy wszyscy widzą to samo?** Każda wiadomość w liście mówi, z podpisem nadawcy, co nadawca widział wcześniej. Jeśli coś się nie zgadza, Relay oznacza to miejsce i ostrzega nad polem tekstowym: czegoś brakuje, zmieniono kolejność albo inni widzą inną rozmowę. Nic nie jest blokowane. Otwórz szczegóły, wybierz *Czy wszyscy widzą to samo?* i porównaj numer z innymi przez telefon. Jeśli jest inny, powiadom administratora. Potem wybierz *Sprawdzone*; oznaczenie w rozmowie pozostaje. Brak najnowszej wiadomości widać dopiero wtedy, gdy ktoś znowu napisze.

Gdy wiadomości już nie ma, Relay mówi dlaczego: kto ją usunął, że wygasła albo że nikt nie podpisał usunięcia. To ostatnie może też wynikać ze starszej wersji aplikacji. Jeśli zegar nadawcy wskazuje co innego niż serwer, widać oba czasy.

**Klucze tylko na urządzeniach:** tworząc *List zalakowany*, możesz wybrać *Trzymaj klucze tylko na urządzeniach*. Nowe urządzenie nie pokaże wtedy niczego wcześniejszego, a kto straci wszystkie urządzenia, nie przeczyta już wiadomości. Wszyscy w kanale potrzebują do tego aktualnej aplikacji.

## Obrazy, filmy i pliki PDF

*Dodaj plik* albo wklej obraz. Opisuj obrazy dla osób, które nie mogą ich zobaczyć.

Obrazy, filmy i pliki PDF są w wiadomości pokazane w małym rozmiarze. **Kliknij, aby zobaczyć je w dużym.** Możesz pisać dalej, gdy okno jest otwarte.

* **Przesuwaj** je za pasek tytułu, **zmieniaj rozmiar** na każdej krawędzi i w każdym rogu. Przyciski **−**, **+**, **⇄** (druga strona) i **⤢** (cały ekran) robią to samo bez przeciągania.
* **Przewijaj** albo użyj strzałek, aby przejść do następnego obrazu, filmu lub strony. Przejdziesz tak przez wszystko, co jest wczytane w rozmowie.
* **Escape** je zamyka.

Duże pliki wczytują się dopiero po otwarciu, podobnie jak wszystkie pliki od osób, których dobrze nie znasz. Przed wysłaniem Relay usuwa miejsce, czas i urządzenie ze zdjęć, filmów i plików PDF. Pod plikiem możesz wybrać wysłanie oryginału. Jedno i drugie zmienisz w *Ustawienia → Ochrona danych*.

## Twoja lista

Tylko ty widzisz, jak uporządkowana jest twoja lista, i jest ona taka sama na wszystkich twoich urządzeniach.

* **Ostatnie nieprzeczytane:** to, co nowe, jest na górze. *Uporządkuj tę listę* ustala, ile tego jest: 5, 10 albo nic.
* **Ulubione:** gwiazdka nad rozmową.
* **Własne kategorie** dla osób i kanałów: w szczegółach rozmowy, w części *Na mojej liście*. *Uporządkuj tę listę* zmienia ich nazwy i kolejność. Ulubiona rozmowa z kategorią jest w obu miejscach.
* **Zwijanie grupy:** kliknij jej nagłówek, na przykład *Ulubione*, *Kanały*, *Osoby* lub kategorię. Strzałka wskazuje w dół, gdy grupa jest otwarta, i w górę, gdy jest zwinięta. Zwinięta grupa nadal pokazuje otwartą rozmowę.
* **Żółta liczba** przy kanale lub osobie mówi, ile jest nieprzeczytanych wiadomości; do tego czasu nazwa jest pogrubiona. *@* znaczy, że ktoś o tobie wspomniał. Nagłówek zwiniętej grupy pokazuje sumę wszystkiego, co w niej jest.
* **Menu •••** po prawej stronie każdego kanału i każdej osoby zbiera to, co najważniejsze: informacje, oznaczanie jako przeczytane, ulubione, kategorię, powiadomienia, dodawanie osób, archiwum i opuszczanie. Pojawia się, gdy mysz jest nad wpisem; na telefonach jest zawsze. Klawiaturą dojdziesz do niego przez Tab, a w środku poruszasz się strzałkami.
* **Archiwum:** *Przenieś do mojego archiwum* odkłada rozmowę, tylko dla ciebie. Prywatna rozmowa wraca, gdy ktoś napisze. Administrator kanału może też zamknąć go dla wszystkich.

*Archiwum* na liście pokazuje, co w nim jest. Możesz to otworzyć, przywrócić, zapisać albo **usunąć na zawsze**. Usunięcie prywatnej rozmowy oznacza, że ją opuszczasz; inni zachowują swoją część. Usunięcie kanału kasuje go dla wszystkich i na wszystkich serwerach, a mogą to zrobić tylko jego administratorzy.

**Zapisz kopię zapasową** zapisuje rozmowę w pliku ZIP, na życzenie ze wszystkimi obrazami i plikami. Otworzysz go w każdej przeglądarce, bez Relay. Plik nie jest szyfrowany, więc trzymaj go w bezpiecznym miejscu.

## Twój obrazek

Bez obrazka Relay pokazuje twoje inicjały. W *Ustawienia → Profil* możesz użyć zdjęcia albo wybrać jedną z narysowanych twarzy. Inni widzą go tylko, jeśli macie wspólny zespół lub kanał; zmienisz to w *Ustawienia → Ochrona danych*. Nie jest szyfrowany end-to-end.

## Twoja wizytówka

Wizytówka przedstawia cię innym: co robisz, gdzie pracujesz i jak się z tobą skontaktować. To ty decydujesz, czy ją masz i co na niej jest.

* **Napisz ją** w *Ustawienia → Moja wizytówka*. Wszystko jest dobrowolne: jedno zdanie, zaimki, stanowisko, dział, organizacja, miasto i kraj, języki, umiejętności, zainteresowania, otwartość na kontakt, kilka zdań o tobie oraz adresy e-mail, numery telefonów i strony WWW. *Prywatne* przy kontakcie mówi, że nie jest służbowy. Inni i tak go widzą.
* **Opublikuj ją:** *Opublikuj* pokazuje wizytówkę w kanale *Community*. *Zapisz jako szkic* zachowuje ją tylko dla ciebie.
* **Zmieniaj ją** w tym samym miejscu, kiedy chcesz. Opublikowana wizytówka zmienia się od razu dla wszystkich.
* **Wycofaj:** wizytówka znika z *Community* i znów jest szkicem.
* **Usuń wizytówkę** kasuje ją na dobre.

To wszystko potrafi też [bot powitalny](#bot-powitalny). Napisz do niego `/card`.

### Community

Kanał *Community* zbiera opublikowane wizytówki. Przeszukuj je albo filtruj według organizacji, miejsca, umiejętności lub zainteresowania, języka i otwartości na kontakt. Wybierz nazwisko, aby zobaczyć całą wizytówkę.

Wizytówkę osoby zobaczysz też, gdy klikniesz jej obrazek lub nazwę przy wiadomości albo na liście członków. *Zapisz jako vCard* przenosi ją do książki adresowej, z każdym programem, który czyta vCard.

Wizytówki widzą wszyscy członkowie twojego serwera. Goście, nowi członkowie i inne serwery ich nie widzą, ale goście i nowi członkowie mogą opublikować własną. Wizytówki to pocztówki: operator serwera może je przeczytać. Administrator może usunąć wizytówkę z *Community*; zachowujesz ją wtedy jako szkic.

## Kanały i zespoły

*Nowy kanał* pyta, jak bardzo jest poufny i kto może go znaleźć. Jako administrator kanału możesz dodawać i usuwać osoby oraz decydować, jak długo przechowywane są wiadomości. Gdy ktoś zostaje usunięty, klucze zmieniają się od razu.

Jeśli opcja *Mogą dołączać osoby z połączonych serwerów* jest włączona, kopie wiadomości są też na ich serwerach. Szczegóły pokazują, na których.

**Kanały innych serwerów:** *Znajdź kanały* szuka też na połączonych serwerach i podaje serwer przy każdym wyniku. Kanał można tam znaleźć, jeśli jest pocztówką, jeśli każdy może dołączyć i jeśli mogą dołączać osoby z połączonych serwerów. To ostatnie administrator kanału może włączyć później, w szczegółach w części *Nazwa i przechowywanie*.

**Grupy:** jeśli twoja organizacja ich używa, możesz wpuścić do kanału całą grupę, w jego szczegółach. Kto później dołączy do grupy, także wejdzie. W kanałach szyfrowanych Relay najpierw prosi cię o potwierdzenie nowych osób, aby nikt nie wszedł niezauważony.

## Powiadomienia

*Ustawienia → Powiadomienia* decydują o wszystkich rozmowach, a szczegóły rozmowy tylko o tej jednej.

* **Na twoich urządzeniach:** od razu, co godzinę, codziennie, co tydzień albo nigdy. Działa to, gdy Relay jest otwarty, także w tle. Przeglądarka najpierw pyta o zgodę.
* **E-mailem:** te same możliwości. Najpierw wpisz swój adres w części *Adres e-mail* i potwierdź go kodem. E-mail dostajesz tylko o nieprzeczytanych wiadomościach.

Powiadomienie mówi, gdzie jest coś nowego i ile tego jest, nigdy co napisano.

Na telefonach i tabletach aplikacja nie może jeszcze powiadamiać. Użyj tam e-maila.

## Szukaj

Wyszukiwanie obejmuje wszystkie twoje rozmowy. Zaszyfrowane wiadomości są przeszukiwane na twoim urządzeniu, więc za pierwszym razem może to chwilę potrwać. *Szukaj także w archiwum* uwzględnia to, co ty lub inni przenieśliście do archiwum. *Pocztówki* przeszukuje także serwer, który poznaje przy tym szukane słowa. Wyłączysz to w *Ustawienia → Ochrona danych*.

## Kolejne urządzenie

Używaj Relay na tylu urządzeniach, na ilu chcesz, jednocześnie: na komputerach z Windows, macOS i Linuksem, telefonach, tabletach i w przeglądarkach. Otwórz go tam i zaloguj się. Rozmowy i ich historia pojawiają się same, a urządzenia nawzajem się aktualizują: co jest przeczytane, ulubione, kategorie, archiwum, obrazek, kolory, język i czyje numery bezpieczeństwa są porównane. W *Ustawienia → Twoje urządzenia* możesz wylogować zgubione urządzenie.

**Jeśli je skradziono**, wylogowanie nie wystarczy, bo złodziej może mieć twoje klucze. W tym samym miejscu wybierz *Skradziono mi urządzenie*. Potrzebujesz kodu odzyskiwania lub pliku klucza i wybierasz nowe hasło. Konto zaczyna wtedy z nowymi kluczami: stare hasło, kod i plik klucza nie są już nic warte. Wiadomości zostają na tym urządzeniu. Kontakty zostaną raz zapytane, czy to naprawdę ty, więc zadzwoń do nich.

## Nigdy nie trać dostępu

Twoje wiadomości są zamknięte twoim hasłem. Nie możemy ich za ciebie otworzyć, więc miej **co najmniej dwa** z tych kluczy:

| Klucz | Warto wiedzieć |
|---|---|
| **Kod odzyskiwania** | Na papierze. Nowy zastępuje stary |
| **Plik klucza** | *Ustawienia → Logowanie i bezpieczeństwo → Zapisz plik klucza.* Zapisz go na pamięci USB w bezpiecznym miejscu, nie obok komputera. Hasło chroni go, gdyby ktoś go znalazł. Nowy plik zastępuje stary |
| **Klucz dostępu (passkey)** | Tylko w przeglądarce |
| **Zalogowane urządzenie** | Pozwala wybrać nowe hasło z kodem wysłanym e-mailem |

**Aby odzyskać klucz** po problemie, otwórz Relay, wybierz *Nie pamiętasz hasła?*, a potem *Użyj kodu odzyskiwania* albo *Użyj pliku klucza*. Wszystko znów jest na miejscu.

**Jeśli wszystkie przepadły**, a adres e-mail jest potwierdzony, wybierz *Zacznij od nowa przez e-mail*. Zachowujesz konto i kanały, ale zaczynasz z nowymi kluczami: wcześniejsze zaszyfrowane wiadomości pozostają zamknięte. Inni członkowie widzą, że twój klucz się zmienił, i muszą cię znów wpuścić. Jeśli później znajdziesz stare hasło, kod lub plik klucza, otworzą je *Ustawienia → Wiadomości sprzed nowego początku*.

## Więcej bezpieczeństwa

W *Ustawienia → Logowanie i bezpieczeństwo*:

* **Klucz dostępu (passkey):** loguj się odciskiem palca, twarzą lub kluczem bezpieczeństwa. Niektóre przeglądarki i urządzenia nie obsługują tego dla kont szyfrowanych, a zainstalowane aplikacje jeszcze nie.
* **Drugi składnik:** kod z aplikacji na telefonie, oprócz hasła.
* **Blokada aplikacji:** krótki kod dla tego urządzenia, w *Ustawienia → Ochrona danych*. Chroni przed innymi, gdy zostawisz odblokowane urządzenie. Jeśli go nie pamiętasz, wyloguj się i zaloguj ponownie.

Jeśli ktoś zmieni twoje hasło lub zaloguje się na nowym urządzeniu, powiedzą ci o tym wszystkie twoje urządzenia, a jeśli masz wpisany adres, dostaniesz też e-mail. Jeśli to nie ty, wybierz *To nie ja*.

**Czy to na pewno ta osoba?** Otwórz osobę i porównajcie numer bezpieczeństwa przez telefon. Jeśli numery są takie same, nikt nie podsłuchuje. Jeśli Relay ostrzega, że klucz się zmienił, zanim zaczniesz pisać dalej, zapytaj tę osobę przez telefon.

Strona internetowa pochodzi z twojego serwera. Jeśli musisz chronić się przed operatorem serwera, używaj zainstalowanej aplikacji.

## Nieznajome osoby

**Prośby:** ktoś, z kim nie masz wspólnego zespołu ani kanału, nie może po prostu do ciebie napisać. Taka osoba pojawia się w części *Prośby* na górze listy, z nazwą, serwerem i krótkim przedstawieniem się. Nie dowiaduje się, czy to widzisz. Przyjmij, odrzuć, zablokuj lub zgłoś. Gdy piszesz do kogoś po raz pierwszy, możesz przedstawić się w ten sam sposób. Operatorzy serwerów mogą przeczytać to przedstawienie.

**Zablokuj:** w menu *•••* prywatnej rozmowy i przy każdej osobie. Zablokowana osoba nie może do ciebie pisać ani nigdzie cię dodać i nie dowiaduje się o tym. We wspólnych kanałach jej wiadomości są ukryte. Możesz też zablokować cały serwer. Lista jest w *Ustawienia → Ochrona danych*.

**Zgłoś:** informuje administrację twojego serwera o danej osobie. To ty wybierasz, które wiadomości zobaczy.

### Rozpoznaj oszustwo

Oszuści często postępują tak samo:

* Popędzają cię albo proszą o zachowanie tajemnicy.
* Proszą o pieniądze, karty podarunkowe lub kryptowaluty, często ze smutną lub ekscytującą historią.
* Pytają o kod lub hasło. Nikt uczciwy tego nie potrzebuje.
* Piszą pod imieniem kogoś, kogo znasz, z nowego konta lub innego serwera.
* Wkrótce chcą kontynuować w innej aplikacji.

**Co pomaga:** Zadzwoń do tej osoby na numer, który już masz. Zablokuj i zgłoś tego, kto kłamie. Jeśli już zapłacono, od razu zadzwoń do banku i na policję.

Jeśli wiadomość od nowej osoby tak wygląda, Relay cię ostrzega. Zauważa to samo twoje urządzenie i nic nie jest wysyłane.

## Dostępność

Relay działa z klawiaturą i czytnikami ekranu, w jasnych i ciemnych kolorach i z tekstem powiększonym do 200 procent. Tab prowadzi od obszaru do obszaru, a pierwszy Tab proponuje *Przejdź do wiadomości*. Na listach używaj strzałek. Nowe wiadomości są odczytywane. Rozmiar tekstu, kontrast i ograniczenie ruchu są takie jak w twoim urządzeniu. Jeśli coś utrudnia ci korzystanie, powiedz o tym administracji.

## Ustawienia

*Ustawienia* na dole listy mają osiem części. Na komputerach ich nazwy są po lewej; na telefonach kryją się za przyciskiem ☰ u góry.

| Część | Co tam robisz |
|---|---|
| Profil | Obrazek i nazwa, adres dla osób z innych serwerów, wylogowanie |
| Moja wizytówka | Przedstaw się innym |
| Wygląd | Język i kolory |
| Powiadomienia | Na urządzeniach i e-mailem, twój adres e-mail |
| Ochrona danych | Kto może do ciebie pisać, czego dowiadują się inni i serwer, blokada aplikacji, co jest przechowywane |
| Logowanie i bezpieczeństwo | Hasło, drugi składnik, klucz dostępu, kod odzyskiwania, plik klucza |
| Twoje urządzenia | Sprawdź, gdzie trwa sesja, i wyloguj urządzenie |
| Twoje dane | Pobierz wszystko, usuń konto |

## Pomoc

| Problem | Co zrobić |
|---|---|
| Zapomniane hasło | [Nigdy nie trać dostępu](#nigdy-nie-trać-dostępu) |
| Wszystko stracone i brak adresu e-mail | Nikt nie może otworzyć twoich wiadomości. Poproś o nowe konto |
| Nie mogę znaleźć osoby lub kanału | Możliwe, że masz rolę *nowy członek*. Zapytaj administrację |
| *Temu urządzeniu brakuje jeszcze klucza* | Poczekaj, aż inny członek będzie online. Stanie się to samo |
| *Napisana przed twoim dołączeniem* | Nie możesz tego przeczytać; tak ma być |
| *Relay jest otwarty w innej karcie* | Kluczy może używać tylko jedna karta. Wybierz *Użyj tutaj* |
| Zgubiony telefon z drugim składnikiem | Administracja może go usunąć |
| Brak wieści, gdy Relay jest zamknięty | Włącz powiadomienia e-mailem |

### Bot powitalny

Jeśli twój serwer go ma, przy pierwszym wejściu otwarta jest rozmowa z *Botem powitalnym*. Pokazuje wiadomość od administracji i odpowiada na pytania na podstawie tego podręcznika. To program bez sztucznej inteligencji: szuka twoich słów w podręczniku i pokazuje pasującą część. Napisz kilka słów, na przykład `zapomniane hasło`, albo użyj polecenia:

| Polecenie | Co dostajesz |
|---|---|
| `/start` | Pierwsze kroki |
| `/guide` | Wszystkie tematy. `/guide 3` pokazuje trzeci, `/guide szukaj` ten o tej nazwie |
| `/ask` i pytanie | Odpowiedź. Działa też bez `/ask` |
| `/card` | Twoja wizytówka. Pod spodem, w tej samej wiadomości, możesz wpisać wiersze do zmiany, na przykład `Miasto: Gdańsk`. `/card publish` ją publikuje, `/card hide` wycofuje, `/card delete` usuwa, a `/card help` wszystko wyjaśnia |
| `/cards` i słowa | Osoby, których wizytówki pasują, na przykład `/cards szachy` |
| `/welcome` | Jeszcze raz wiadomość powitalna |

Ta rozmowa to *Pocztówka*, więc operator serwera może ją przeczytać. Nikogo innego w niej nie ma. *Usuń na zawsze* w jej szczegółach ją kasuje. *Zapytaj bota powitalnego* na liście lub w pomocy (`/help`) otwiera ją ponownie.

## Twoje dane

W *Ustawienia → Twoje dane* możesz pobrać wszystko, co serwer o tobie przechowuje, i usunąć konto. Usunięcia nie można cofnąć.
