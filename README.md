<p align="center">
  <img src="docs/logo.svg" alt="decumuloFire" width="360">
</p>

<p align="center"><b>Dashboard del portafoglio e gestore di decumulo FIRE</b><br>
regola <i>Guardrail + minimo</i> · prezzi Yahoo Finance · inflazione BCE · import <code>importFideuram</code> e <code>importCSV</code></p>

---

**decumuloFire** è un'app desktop (macOS, Linux, Windows) scritta in Rust con interfaccia Slint.
Serve a chi vive del proprio portafoglio (FIRE, *Financial Independence, Retire Early*) e vuole
sapere **ogni anno quanto può spendere** e **ogni mese cosa vendere** per pagarsi la rata, tenendo conto di
inflazione, tasse, pensione futura e allocazione target.

**decumuloFire lavora durante il FIRE, non prima.** Non è un simulatore per capire quando smettere di
lavorare. Se non si è in FIRE si può comunque usarlo per **seguire il portafoglio** (posizioni,
plusvalenze, tasse in caso di vendita) e indicare la data di inizio: il FIRE partirà da quel giorno.

> [!WARNING]
> **Avvertenze, da leggere prima dell'uso.**
>
> * decumuloFire è uno strumento di calcolo personale. **Non è una consulenza finanziaria, fiscale o
>   previdenziale** e non è una raccomandazione a comprare o vendere strumenti finanziari.
> * Le regole fiscali sono **semplificate**: aliquote fisse per tipo di strumento, minusvalenze non compensate,
>   nessun bollo, nessuna commissione. Le cifre reali possono essere diverse.
> * Prezzi e storico arrivano da **Yahoo Finance** tramite un'interfaccia non ufficiale che può cambiare,
>   sbagliare o smettere di funzionare senza preavviso. I prezzi vanno sempre controllati prima di vendere.
> * La classificazione automatica dei titoli (azioni, bond, oro e materie prime) è un'euristica sul nome:
>   va verificata in Configurazione.
> * L'app non compra e non vende nulla. **Le decisioni e le loro conseguenze restano di chi usa l'app.**
> * Il programma è fornito **senza alcuna garanzia**, nei limiti previsti dalla licenza GPL-3.0.
> * decumuloFire è un progetto indipendente, **non affiliato né approvato da Fideuram**, Yahoo o dalla BCE.
>   I nomi sono citati solo per indicare i formati e le fonti di dati supportati.

## Indice

1. [Le regole di decumulo applicate](#1-le-regole-di-decumulo-applicate)
2. [Come funziona l'app](#2-come-funziona-lapp)
3. [importFideuram: import dall'export Fideuram](#3-importfideuram-import-dallexport-fideuram)
4. [importCSV: import generico da CSV](#4-importcsv-import-generico-da-csv)
5. [Compilazione e avvio](#5-compilazione-e-avvio)
6. [Licenza](#6-licenza)

---

## 1. Le regole di decumulo applicate

Il metodo è la regola **"Guardrail + minimo"**, una versione dei guardrail di **Guyton e Klinger** con un
minimo di spesa. L'idea in una riga: una volta l'anno, sempre alla stessa data, si decide la **spesa totale
dell'anno S** (prelievo dal portafoglio + eventuale pensione). Durante l'anno S si preleva a rate mensili,
semestrali o annuali.

La decisione parte **sempre dal portafoglio reale** del giorno della revisione (nuovo import) e dalla spesa
decisa l'anno prima. Quanto si è speso davvero non entra nella regola: una spesa più bassa si vede solo
perché il portafoglio è più alto e quindi il tasso di prelievo più basso.

Tutti gli importi di configurazione (spesa minima, pensione) sono in **euro reali** cioè in euro di oggi,
rivalutati automaticamente con l'inflazione.

### 1.1 Primo anno e prelievo iniziale (IWR)

```
prelievo del 1° anno = IWR (prelievo iniziale, default 3,5%) × capitale iniziale
S₁ = prelievo del 1° anno + eventuale pensione già in corso
```

Esempio: 3,5% × 1.000.000 € = **35.000 €/anno**. L'IWR (*initial withdrawal rate*) è il tasso scelto
all'inizio e resta **fisso per tutto il FIRE**: è la base di tutte le soglie della revisione annuale.

Sopra il **4,5%** l'app mostra un avviso: con un prelievo iniziale così alto il rischio di esaurire il
capitale in 35-40 anni cresce molto e le soglie di taglio, che sono in proporzione all'IWR, salgono con lui.

### 1.2 Il profilo di decumulo

Alla prima apertura l'app chiede di scegliere uno dei quattro profili. **La scelta è definitiva**: cambiare
profilo guardando l'andamento dei mercati è proprio l'errore che una regola di decumulo deve evitare.

Per aiutare la scelta la finestra:

* parte con la **Classica** evidenziata e consigliata: nel dubbio va bene lei,
* chiede **cosa conta di più** (lasciare capitale, un equilibrio, spendere di più o spendere tutto
  entro i 93 anni) ed evidenzia il profilo adatto,
* mostra per ogni profilo cosa succede **su 100 € di spesa iniziale** negli scenari del backtest
  (sezione 1.10): quanto scende la spesa con una crisi nei primi anni, quanto si spende e quanto capitale
  resta con mercati asfittici, quanto sale la spesa con mercati buoni.

| | **Prudente** | **Classica** | **Dinamica** | **Die with zero** |
|---|---|---|---|---|
| Base delle soglie B | IWR | IWR | IWR | obiettivo dell'anno |
| Taglio se WR supera | B × 1,15 | B × 1,20 | B × 1,25 | B × 1,20 |
| Entità del taglio | −10% | −10% | −5% | −10% |
| Niente indicizzazione dopo un anno negativo se WR supera | B | B | mai | B |
| Aumento se WR scende sotto | B × 0,75 | B × 0,80 | B × 0,85 | B × 0,80 |
| Entità dell'aumento | +5% | +10% | +10% | +10% |
| Massimo reale (multiplo di S₁) | 130% | 150% | 175% | 300% |
| Niente tagli negli ultimi 15 anni del piano (dai 78 anni) | no | sì | sì | no |

Con l'IWR al 3,5% la Classica taglia sopra il 4,2% e aumenta sotto il 2,8%. **Classica** è la regola
originale di Guyton e Klinger. **Prudente** taglia prima e aumenta poco: protegge il capitale ma la spesa
resta più bassa. **Dinamica** taglia tardi e poco: la spesa è più alta e più stabile ma il capitale è meno
protetto. Il piano arriva a **93 anni**: negli ultimi 15 non ha più senso proteggere il capitale con i tagli.

**Die with zero** è per chi vuole arrivare a 93 anni avendo speso quasi tutto. Le regole sono quelle della
Classica ma le soglie non sono misurate sull'IWR: ogni anno l'app calcola un **obiettivo**, la quota del
portafoglio che lo porterebbe a 93 anni a una piccola riserva di 4 anni del minimo non coperto dalla
pensione (nell'esempio 4 × (25.200 − 7.200) = 72.000 €). L'obiettivo ipotizza un rendimento reale del
**3% l'anno**, prudente rispetto al 5% circa di un portafoglio bilanciato nella storia (sezione 1.11). A 55
anni con un piano fino a 93 l'obiettivo è circa il 4,2%, poi sale con l'età perché restano meno anni da
finanziare: circa 5,6% a 70 anni, 8% a 80, 25% a 90. Con l'obiettivo che sale il tasso di prelievo scende
più spesso sotto la soglia di aumento e la spesa cresce fino al massimo del 300%. Quando arriva la
pensione il prelievo dal portafoglio scende e di solito scatta un aumento. I tagli restano attivi fino
all'ultimo anno: il capitale è pianificato per scendere e il freno serve soprattutto alla fine. Die with zero chiede l'anno di nascita in Configurazione.

> [!IMPORTANT]
> **Die with zero non è il profilo consigliato.** È adatto a chi ha una pensione che copre buona parte delle
> spese essenziali e non vuole lasciare eredità. Prima di sceglierlo conviene sapere che:
>
> * oltre i 93 anni restano solo la pensione e la riserva, mentre la Classica di solito lascia più del
>   capitale iniziale,
> * i tagli restano attivi anche in vecchiaia: nei backtest storici la spesa scende ancora dopo gli 80 anni
>   in 18 partenze su 79. Nel caso peggiore (USA 1952) passa da circa 99.900 € a 69 anni a 57.300 € a 85,
> * tutto si basa su un rendimento reale previsto del 3%: con mercati più deboli per decenni a 93 anni si
>   arriva sotto la riserva (2 partenze storiche su 79 e lo scenario dei mercati asfittici),
> * la Classica è la regola pubblicata e studiata da Guyton e Klinger, Die with zero è una variante di
>   questa app provata solo con i backtest del README.
>
> La finestra di scelta riporta la stessa avvertenza.

Dalla versione 1.5 il profilo **Legacy** con le soglie fisse delle prime versioni non esiste più. Chi lo
aveva all'apertura vede la finestra di scelta: il FIRE già avviato resta com'è e l'IWR di partenza non cambia.

### 1.3 Revisione annuale (i guardrail)

Alla data fissa di revisione (l'anniversario dell'inizio FIRE) l'app calcola:

1. **Spesa indicizzata** = S dell'anno prima × (1 + inflazione dall'ultima revisione)
2. **Tasso di prelievo corrente**
   `WR = (spesa indicizzata − pensione) / valore del portafoglio`
3. Poi applica **il primo ramo vero** con le soglie del profilo:

| Ramo           | Condizione                                                   | Nuova spesa S                              |
|----------------|--------------------------------------------------------------|--------------------------------------------|
| **TAGLIO**     | WR sopra la soglia di taglio (vedi la tabella dei profili)   | S dell'anno prima **meno il taglio**       |
| **CONGELA**    | anno negativo **e** WR sopra l'IWR (non con Dinamica)        | S dell'anno prima (nessuna indicizzazione) |
| **PROSPERITÀ** | WR sotto la soglia di aumento                                | spesa indicizzata **più l'aumento**        |
| **INDICIZZA**  | in tutti gli altri casi                                      | spesa indicizzata                          |

"Anno negativo" significa che il rendimento del portafoglio negli ultimi 12 mesi è sotto zero.

Dopo il ramo, S viene limitata tra:

* **minimo** = spesa minima mensile × 12 (pensione inclusa), es. 2.100 €/mese → 25.200 €/anno,
* **massimo** = 130%, 150%, 175% o 300% della spesa del primo anno secondo il profilo,

entrambi rivalutati per l'inflazione cumulata dall'avvio. **Il minimo prevale sempre**, anche su un taglio:
è il livello sotto cui la spesa non scende mai (sezione 1.4).

### 1.4 Il minimo di spesa

Il minimo è la **spesa annua sotto cui la regola non scende mai**, qualunque cosa succeda ai mercati. Si
imposta in Configurazione come *Spesa minima mensile*: l'app la moltiplica per 12 e la rivaluta ogni anno
con l'inflazione: in euro di oggi resta costante.

**Cosa comprende.** È la spesa totale, **pensione inclusa**. Con un minimo di 2.100 €/mese (25.200 €/anno)
e una pensione di 600 €/mese (7.200 €/anno), dall'età di pensione il portafoglio deve coprire al minimo
18.000 € l'anno. Prima della pensione li copre tutti.

**Quando interviene.** Le soglie della sezione 1.3 decidono un taglio del 10% (5% con Dinamica) rispetto
all'anno prima. Se dopo il taglio la spesa finisce sotto il minimo, la spesa diventa il minimo. Esempio con
la Classica e una crisi nei primi anni:

| Anno | Decisione | Spesa |
|------|-----------|------:|
| 1 | primo anno | 35.000 € |
| 2 | taglio del 10% | 30.882 € |
| 3 | taglio del 10% | 27.249 € |
| 4 | taglio del 10% (24.524 €), fermato al minimo | 25.200 € |
| 5 e seguenti | finché il tasso di prelievo non scende sotto la soglia di aumento | 25.200 € |

**Cosa non fa.** Il minimo protegge la spesa, **non il capitale**. Quando interviene si preleva più di quanto
la regola vorrebbe e il portafoglio scende più in fretta. Se i mercati restano deboli per molti anni un
minimo troppo alto può esaurire il capitale. Con 0 non c'è nessun minimo: i tagli continuano finché le
soglie lo chiedono.

**Come sceglierlo.** Il minimo dovrebbe coprire le **spese essenziali**: casa, cibo, utenze, salute,
assicurazioni, trasporti. Le spese che si possono rinviare (viaggi, auto nuova, regali) restano sopra il
minimo e sono quelle che i tagli riducono. Conta molto il rapporto con la spesa del primo anno:

| Minimo rispetto alla spesa del primo anno | Cosa succede (backtest della sezione 1.11) |
|-------------------------------------------|--------------------------------------------|
| fino al 60% circa | interviene quasi mai: le soglie bastano da sole |
| 60-75% | interviene negli anni difficili e ferma i tagli dopo qualche riduzione |
| oltre il 75% | interviene spesso e la regola si avvicina a un prelievo fisso. L'app mostra un avviso |
| oltre il 90% | i guardrail non hanno quasi più margine: con mercati deboli per decenni il capitale può esaurirsi |

Nell'esempio del README il minimo di 25.200 € è il 72% della spesa iniziale di 35.000 €. Il minimo va
comunque impostato sulle spese essenziali reali, anche se è alto: l'avviso segnala che il piano ha poco
margine e che servirebbe un capitale più grande. Alzarlo oltre il necessario invece non conviene: un minimo
alto **non fa spendere di più** nella media degli anni, toglie solo flessibilità.

**Con Die with zero** il minimo decide anche la riserva finale: 4 anni del minimo non coperto dalla
pensione, nell'esempio 4 × (25.200 − 7.200) = 72.000 €.

### 1.5 Pensione

Fino all'età di pensione (default 67 anni, modificabile) la pensione vale 0. Da quell'età l'importo netto
mensile indicato (in euro di oggi, poi rivalutato) **sostituisce parte del prelievo** senza cambiare la spesa:

```
prelievo dal portafoglio W = S − pensione
```

Non c'è alcun ricalcolo del tasso al momento della pensione. Se l'importo non è ancora noto si lascia 0:
si può aggiornare in qualsiasi momento.

### 1.6 Rate e liquidità

Ogni rata (W ÷ 12, ÷ 2 o ÷ 1 secondo la frequenza scelta) si paga **prima con la liquidità** oltre la
liquidità minima impostata. Solo quando la liquidità non basta l'app propone le vendite per la rata.

### 1.7 Cosa vendere

Il piano di vendita segue quest'ordine:

1. **Azionario negativo a 12 mesi** → si vendono **solo bond, oro e materie prime**: le azioni restano
   investite per recuperare.
2. Si vende **prima dalle classi sovrappeso** rispetto a `target × (portafoglio − prelievo)`, in proporzione
   all'eccesso.
3. Poi dal resto delle classi vendibili, in proporzione al valore.
4. Dentro ogni classe si vende **prima lo strumento con la plusvalenza percentuale più bassa** (meno tasse
   per euro incassato).
5. Si vendono quote intere, **al lordo quanto basta per ottenere il netto** della rata.

Tasse sulla plusvalenza (modificabili in Configurazione):

| Tipo      | Strumenti                                                          | Aliquota |
|-----------|--------------------------------------------------------------------|---------:|
| `Stock`   | azioni ed ETF azionari                                             | **26%**  |
| `BondGov` | titoli di Stato (BTP, BOT…) ed ETF di bond governativi             | **12,5%** |
| `Bond`    | obbligazioni societarie, ETF corporate, high yield o misti         | **26%**  |
| `Gold`    | ETC su oro e materie prime                                         | **26%**  |

Per gli ETF obbligazionari misti (per esempio gli *Aggregate*) l'aliquota reale sta tra 12,5% e 26% e
dipende dalla quota di titoli di Stato. L'app usa il 26%, la stima più prudente. Per target e
ribilanciamento `Bond` e `BondGov` sono la stessa classe. Le minusvalenze non vengono ancora compensate.

### 1.8 Ribilanciamento

Se dopo il prelievo dell'anno una classe (azioni, bond, oro e materie prime) si allontana **più di 5 punti**
dalla sua allocazione target, la revisione propone un **ribilanciamento completo** al target, con gli importi
da comprare e vendere per ciascuna classe.

### 1.9 Esempio numerico

Profilo Classica, spesa iniziale 35.000 € (IWR 3,5%), minimo 25.200 €, pensione 600 €/mese da 67 anni:

| Età | Inflazione | Portafoglio | Rend. 12 mesi | Ramo       | Spesa S     | Dal portafoglio W |
|----:|-----------:|------------:|--------------:|------------|------------:|------------------:|
| 55  | 2,0%       | 910.000 €   | +1%           | INDICIZZA  | 35.700 €    | 35.700 €          |
| 56  | 3,0%       | 1.000.000 € | +12%          | INDICIZZA  | 36.771 €    | 36.771 €          |
| 57  | 2,5%       | 800.000 €   | −17%          | TAGLIO     | 33.094 €    | 33.094 €          |
| 58  | 2,0%       | 740.000 €   | −5%           | TAGLIO     | 29.785 €    | 29.785 €          |
| 59  | 3,0%       | 570.000 €   | −20%          | TAGLIO → **minimo** | 28.510 € | 28.510 €     |
| 60  | 2,0%       | 1.290.000 € | +30%          | PROSPERITÀ | 31.988 €    | 31.988 €          |
| 61  | 2,0%       | 1.710.000 € | +25%          | PROSPERITÀ | 35.891 €    | 35.891 €          |
| 67  | 2,0%       | 1.140.000 € | +5%           | PROSPERITÀ | 40.270 €    | 31.625 € (pensione 8.644 €) |
| 68  | 6,0%       | 430.000 €   | −10%          | TAGLIO     | 36.243 €    | 27.080 € (pensione 9.163 €) |

Questi valori sono verificati dai test automatici (`cargo test`).

### 1.10 Backtest dei profili

Come si comportano i profili quando i mercati vanno male, bene o così così? Il backtest simula 38 anni di
FIRE, dai 55 ai 93, su sei scenari sintetici e poi sui dati storici reali (sezione 1.11). Ogni scenario è
una sequenza di rendimenti reali annui di un portafoglio bilanciato (circa 60% azioni e 40% bond) con la sua
inflazione. Ogni anno la regola decide
la spesa, il prelievo esce dal portafoglio e poi il portafoglio rende quanto previsto dallo scenario.
Tasse, costi e regole di vendita non sono simulati: i numeri servono a **confrontare i profili**, non a
prevedere il futuro. La tabella si rigenera con `decumulofire --backtest`.

**Da dove vengono gli scenari.** Non sono serie storiche: il programma li genera da poche sequenze di base
di rendimenti reali e inflazione, scelte con ordini di grandezza prudenti rispetto alla storia (sezione
1.11).

* Il decennio **nella media** rende in media il 3,5% reale l'anno con due anni negativi (7, 4, −5, 11, 3,
  6, −3, 8, 1 e 3%). È più prudente della storia: un portafoglio 60/40 americano ha reso il 5,2% reale
  l'anno dal 1928 al 2025.
* La **crisi** (−18%, −12%, −8%, poi +15% e +10%) è più dura del 2000-2002 (−2%, −6%, −9% reali per il
  60/40 americano) e vicina al 1973-1974 (−15% e −24%).
* La **stagflazione** (inflazione tra 5% e 14% per otto anni) è simile agli Stati Uniti del 1973-1981,
  quando l'inflazione arrivò al 13%.
* **Prosperità** e **mercati asfittici** spostano il decennio tipico di 3 punti in su o in giù.

Scenari semplici e leggibili servono a confrontare i profili, i dati storici della sezione 1.11 dicono come
sarebbe andata davvero.

Ipotesi: capitale iniziale 1.000.000 €, 55 anni, prelievo iniziale (IWR) 3,5% = 35.000 €/anno, minimo 25.200 €/anno, pensione 7.200 €/anno da 67 anni, piano fino a 93 anni. Importi in euro reali (di inizio FIRE).

Die with zero punta a lasciare a 93 anni 4 anni di minimo non coperto dalla pensione (72.000 €).

#### Mercati nella media

Dieci anni tipici ripetuti: rendimento reale medio 3,5% e inflazione 2%.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 36.006 € | 33.641 € | 38.944 € | 0 | 0 | 1.161.088 € |
| Classica      | 37.289 € | 33.641 € | 40.705 € | 0 | 0 | 1.084.269 € |
| Dinamica      | 37.597 € | 35.000 € | 42.350 € | 0 | 0 | 1.041.753 € |
| Die with zero | 53.528 € | 35.000 € | 90.781 € | 0 | 0 | 93.668 € |

#### Crisi iniziale

Tre anni di ribassi subito dopo l'inizio (−18%, −12%, −8% reali) e due anni di ripresa, poi mercati nella media.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 27.119 € | 25.200 € | 35.000 € | 3 | 3 | 733.090 € |
| Classica      | 27.896 € | 25.200 € | 35.000 € | 3 | 3 | 689.548 € |
| Dinamica      | 28.619 € | 26.337 € | 35.000 € | 4 | 0 | 616.130 € |
| Die with zero | 38.343 € | 29.101 € | 62.381 € | 1 | 0 | 75.742 € |

#### Crisi dopo 10 anni

Dieci anni nella media, poi la stessa crisi a 65 anni, poi di nuovo mercati nella media.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 30.624 € | 29.101 € | 35.000 € | 1 | 0 | 700.884 € |
| Classica      | 30.624 € | 29.101 € | 35.000 € | 1 | 0 | 700.884 € |
| Dinamica      | 31.822 € | 30.361 € | 35.000 € | 2 | 0 | 624.319 € |
| Die with zero | 41.650 € | 35.000 € | 59.597 € | 0 | 0 | 85.571 € |

#### Prosperità

Mercati nella media con 3 punti in più ogni anno: rendimento reale medio 6,5%.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 42.094 € | 35.000 € | 45.500 € | 0 | 0 | 4.992.748 € |
| Classica      | 47.255 € | 35.000 € | 52.500 € | 0 | 0 | 4.437.125 € |
| Dinamica      | 53.338 € | 35.000 € | 61.250 € | 0 | 0 | 3.780.975 € |
| Die with zero | 79.407 € | 35.000 € | 105.000 € | 0 | 0 | 1.198.216 € |

#### Mercati asfittici

38 anni di stagnazione: rendimento reale medio 0,5%, inflazione 1,5%.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 27.533 € | 25.200 € | 35.000 € | 14 | 14 | 242.915 € |
| Classica      | 27.933 € | 25.200 € | 35.000 € | 2 | 3 | 225.363 € |
| Dinamica      | 29.302 € | 26.860 € | 35.000 € | 4 | 0 | 168.772 € |
| Die with zero | 32.283 € | 25.200 € | 35.000 € | 7 | 5 | 44.219 € |

#### Stagflazione

Otto anni con inflazione tra 5% e 14% e rendimenti reali negativi (come gli anni '70), poi mercati nella media.

| Profilo       | Spesa media | Spesa minima | Spesa massima | Tagli | Anni al minimo | Capitale reale a 93 anni |
|---------------|------------:|-------------:|--------------:|------:|---------------:|-----------------------:|
| Prudente      | 25.910 € | 25.200 € | 35.000 € | 7 | 7 | 625.694 € |
| Classica      | 26.176 € | 25.200 € | 35.000 € | 4 | 4 | 614.899 € |
| Dinamica      | 26.964 € | 25.200 € | 35.000 € | 3 | 2 | 568.165 € |
| Die with zero | 34.888 € | 26.983 € | 52.583 € | 1 | 0 | 83.200 € |

**Cosa dicono questi numeri**:

* In nessuno scenario il capitale si esaurisce: con 1.000.000 € il minimo di 25.200 € regge anche 38 anni
  di stagnazione. Con un minimo più alto in rapporto al capitale il risultato può cambiare.
* Il caso peggiore per chi spende è la **crisi iniziale**: la spesa scende vicino al minimo e poi risale
  piano, perché con mercati nella media il tasso di prelievo non torna abbastanza in basso da far scattare
  gli aumenti. La stessa crisi dopo 10 anni pesa molto meno.
* Con la **prosperità** la differenza tra i profili è grande: Dinamica spende in media il 27% in più di
  Prudente ma lascia a 93 anni circa 1,2 milioni in meno, comunque molti più del capitale iniziale.
* Nei **mercati asfittici** Prudente taglia 14 volte e resta al minimo per 14 anni. Classica taglia 2 volte
  perché dai 78 anni smette di proteggere il capitale. Dinamica non tocca mai il minimo ma arriva a 93 anni
  con meno capitale di Prudente e Classica.
* Con la **stagflazione** Prudente, Classica e Dinamica passano anni al minimo: l'inflazione alta erode la
  spesa reale e il minimo fa da rete.
* **Die with zero** spende molto di più in quasi tutti gli scenari. Con mercati nella media spende in
  media 53.528 € contro i 37.289 € della Classica e arriva a 93 anni con 93.668 € invece di 1.084.269 €.
  Con la crisi iniziale taglia una volta ma non tocca il minimo e poi risale. Nei mercati asfittici arriva
  a 93 anni con 44.219 €, sotto la riserva: per 38 anni il rendimento resta molto sotto il 3% previsto e
  il minimo prevale sull'obiettivo. Con la prosperità resta comunque molto capitale perché la spesa si
  ferma al massimo del 300%.

### 1.11 Backtest su dati storici

Le stesse regole, con le stesse ipotesi della sezione 1.10, applicate ai **rendimenti annui reali dal 1928
al 2025** di un portafoglio 60% azioni americane (S&P 500 con dividendi) e 40% titoli di Stato americani a
10 anni, ribilanciato ogni anno, con l'inflazione americana. Fonte: Aswath Damodaran, NYU Stern,
[*Historical Returns on Stocks, Bonds and Bills*](https://pages.stern.nyu.edu/~adamodar/New_Home_Page/datafile/histretSPX.html).
Si parte con il FIRE in ogni anno dal 1928 al 1988: **61 partenze** con 38 anni completi di storia.
Questi dati non sono inclusi nel programma: i risultati sono stati calcolati a parte con lo stesso motore.

| Profilo       | Spesa media (mediana) | Spesa media peggiore | Partenze con anni al minimo | Capitale reale a 93 anni (mediana) | Capitale peggiore    | Esaurito |
|---------------|----------------------:|---------------------:|----------------------------:|-----------------------------------:|---------------------:|---------:|
| Prudente      | 39.310 €              | 31.092 € (1966)      | 16 su 61                    | 2.262.294 €                        | 962.158 € (1937)     | mai      |
| Classica      | 42.937 €              | 33.527 € (1966)      | 16 su 61                    | 2.002.685 €                        | 831.110 € (1937)     | mai      |
| Dinamica      | 48.155 €              | 34.797 € (1965)      | 9 su 61                     | 1.647.949 €                        | 758.196 € (1937)     | mai      |
| Die with zero | 68.784 €              | 48.506 € (1965)      | 2 su 61                     | 283.089 €                          | 55.942 € (1937)      | mai      |

Alcune partenze famose (spesa media · anni al minimo · capitale reale a 93 anni):

| Partenza | Prudente | Classica | Dinamica | Die with zero |
|----------|----------|----------|----------|---------------|
| 1929, la Grande Depressione | 34.991 € · 0 · 1.843.650 € | 37.632 € · 0 · 1.649.301 € | 38.428 € · 0 · 1.409.970 € | 54.656 € · 0 · 249.423 € |
| 1937, la ricaduta | 34.592 € · 4 · 962.158 € | 37.871 € · 3 · 831.110 € | 39.174 € · 1 · 758.196 € | 57.367 € · 0 · 55.942 € |
| 1966, l'inizio di 16 anni difficili | 31.092 € · 4 · 1.631.099 € | 33.527 € · 4 · 1.485.044 € | 34.904 € · 3 · 1.342.746 € | 49.201 € · 2 · 275.474 € |
| 1973, la stagflazione | 34.980 € · 9 · 1.926.147 € | 38.483 € · 9 · 1.707.335 € | 41.855 € · 6 · 1.444.517 € | 60.163 € · 2 · 295.615 € |
| 2000, fino al 2025 (26 anni) | 33.008 € · 0 · 1.308.932 € | 34.365 € · 0 · 1.220.190 € | 36.223 € · 0 · 1.117.938 € | 44.486 € · 0 · 762.460 € |
| 2008, fino al 2025 (18 anni) | 34.463 € · 0 · 1.584.294 € | 38.074 € · 0 · 1.497.475 € | 40.051 € · 0 · 1.424.987 € | 48.193 € · 0 · 1.223.447 € |

Per il 2000 e il 2008 la storia finisce prima dei 93 anni: il capitale è quello a fine 2025.

#### Europa dal 1971

Le stesse regole su un portafoglio di esempio in euro: 46% azioni mondiali, 49% titoli di Stato dell'area
euro e 5% argento, ribilanciato ogni anno. Si parte in ogni anno dal 1971 al 1988: **18 partenze**.
L'allocazione serve solo per il backtest: **non è un consiglio di investimento** e non va riutilizzata
come portafoglio reale.

Fonti:

* azioni: indice MSCI World in euro con dividendi, dai grafici di [Curvo](https://curvo.eu/backtest)
* titoli di Stato: Bund decennale ricostruito dai rendimenti [OCSE](https://data-explorer.oecd.org) fino
  al 1998, poi gli indici iBoxx Euro Sovereigns e FTSE EMU Government Bond, sempre da Curvo
* argento: prezzo in euro da Curvo
* inflazione: indice dei prezzi OCSE, Germania fino al 1998 e Italia dal 1999

Anche questi dati non sono inclusi nel programma: le tabelle sono elaborazioni fatte a parte con lo stesso
motore.

| Profilo       | Spesa media (mediana) | Spesa media peggiore | Partenze con anni al minimo | Capitale reale a 93 anni (mediana) | Capitale peggiore    | Esaurito |
|---------------|----------------------:|---------------------:|----------------------------:|-----------------------------------:|---------------------:|---------:|
| Prudente      | 42.606 €              | 36.683 € (1971)      | 3 su 18                     | 3.757.111 €                        | 2.096.983 € (1987)   | mai      |
| Classica      | 48.049 €              | 41.897 € (1971)      | 3 su 18                     | 3.295.944 €                        | 1.726.095 € (1987)   | mai      |
| Dinamica      | 53.999 €              | 46.236 € (1971)      | 0 su 18                     | 2.763.748 €                        | 1.523.531 € (1987)   | mai      |
| Die with zero | 80.431 €              | 66.537 € (1971)      | 0 su 18                     | 651.822 €                          | 161.029 € (1987)     | mai      |

Il periodo europeo è stato favorevole: le partenze finiscono tutte tra il 2008 e il 2025 e comprendono la
lunga discesa dei tassi dagli anni '80, che ha fatto rendere molto i titoli di Stato. Il portafoglio di
esempio ha reso in media il 4,9% reale l'anno.

#### Il prelievo iniziale del 3,5% è prudente?

Per confronto, senza guardrail: un prelievo **fisso** indicizzato all'inflazione, senza pensione, per 38
anni.

* Negli Stati Uniti il 3,5% è esattamente il caso peggiore: con la partenza del 1966 sarebbe stato il
  massimo sostenibile. Tutte le altre partenze avrebbero retto un prelievo più alto.
* In Europa dal 1971 il caso peggiore è stato il 4,9% con il portafoglio di esempio e il 4,5% con un
  60/40 europeo.

Con i guardrail il 3,5% è quindi un punto di partenza prudente: nei casi peggiori la spesa scende e poi
risale, nei casi buoni sale ben oltre il livello iniziale.

#### Il peso del minimo

Il minimo pesa più delle soglie: dice fin dove la spesa può scendere prima che i tagli si fermino. La
tabella ripete le 79 partenze (USA ed Europa) con la Classica cambiando solo il minimo.

| Minimo    | Rispetto alla spesa iniziale | Partenze con anni al minimo | Anni al minimo nel caso peggiore | Spesa media (mediana) | Capitale peggiore a 93 anni |
|----------:|-----------------------------:|----------------------------:|---------------------------------:|----------------------:|----------------------------:|
| 17.500 €  | 50%                          | 0 su 79                     | 0                                | 45.772 €              | 852.752 €                   |
| 21.000 €  | 60%                          | 5 su 79                     | 2                                | 45.772 €              | 852.752 €                   |
| 25.200 €  | 72%                          | 19 su 79                    | 9                                | 45.772 €              | 831.110 €                   |
| 30.000 €  | 86%                          | 30 su 79                    | 14                               | 45.907 €              | 755.034 €                   |
| 34.300 €  | 98%                          | 44 su 79                    | 25                               | 46.290 €              | 631.214 €                   |

* Fino a circa il 60% della spesa iniziale il minimo non interviene quasi mai: le soglie bastano da sole.
* Un minimo alto **non fa spendere di più**: la spesa media resta quasi uguale. Toglie solo flessibilità e
  il capitale si consuma più in fretta.
* Oltre l'80% della spesa iniziale la regola diventa quasi un prelievo fisso. Negli scenari sintetici con
  un minimo di 34.300 € i mercati asfittici esauriscono il capitale a 91 anni con tutti i profili.

Per questo la Configurazione avvisa quando il minimo supera il 75% della spesa del primo anno.

**Cosa dicono questi numeri**:

* Nessun profilo esaurisce il capitale in nessuna delle 79 partenze. Le partenze più difficili sono il 1937
  e quelle americane tra il 1966 e il 1973: con Prudente e Classica la spesa resta al minimo per 3-9 anni.
* Stati Uniti dal 1928 ed Europa dal 1971 sono stati periodi buoni per chi investiva. Altri mercati e
  altri periodi, ad esempio il Giappone dal 1990, sono andati molto peggio: questi risultati non sono una
  garanzia.
* **Die with zero** spende in mediana il 60% in più della Classica (68.784 € contro 42.937 € negli Stati
  Uniti) e non esaurisce mai il capitale. Nel caso peggiore, la partenza del 1937, arriva a 93 anni con
  55.942 €, sotto la riserva di 72.000 €. Quando i mercati rendono più del 3% previsto resta comunque più
  della riserva (in mediana circa 280.000 € negli Stati Uniti e 650.000 € in Europa): il guadagno si
  accumula e la spesa si ferma al massimo del 300%.

---

## 2. Come funziona l'app

### Le tre pagine

* **Dashboard**: tutte le posizioni con prezzo, variazione del giorno, quantità, prezzo medio di carico (PMC),
  controvalore, utile, **tassa per quota e tasse se vendi tutto**, peso in portafoglio. In alto i totali:
  patrimonio, investimenti, liquidità, plusvalenza, variazione di oggi e **netto dopo le tasse**.
* **FIRE**: la decisione in vigore (spesa dell'anno, prelievo, pensione), la **rata** con il **piano di
  vendita** proposto, la **revisione annuale** con lo stato di ogni regola (verde = favorevole,
  rosso = regola protettiva scattata), il pulsante *Metodo e revisione dell'anno* che spiega i calcoli passo
  per passo e il massimo storico (ATH) del portafoglio. Prima del FIRE mostra solo quando e come inizierà.
* **Configurazione**: posizioni (aggiungi, modifica, elimina), liquidità, aliquote fiscali e parametri FIRE:
  anno di nascita, prelievo iniziale IWR (%), spesa minima mensile, pensione netta mensile ed età, inflazione manuale
  (vuoto = automatica), liquidità minima, allocazione target azioni/bond/oro e materie prime, data di inizio
  FIRE, capitale iniziale e spesa in vigore.

### Da dove arrivano i dati

| Dato                         | Fonte                                                                       |
|------------------------------|-----------------------------------------------------------------------------|
| Prezzi                       | Yahoo Finance, se il ticker manca viene ricavato dall'ISIN                  |
| Inflazione                   | HICP Italia (Eurostat, tramite l'API della BCE), indice mensile             |
| ATH e rendimento a 12 mesi   | ricostruiti dallo storico settimanale a 5 anni con le quantità attuali      |

I prezzi si aggiornano all'avvio e poi **ogni 5 minuti** (o con *Aggiorna*), inflazione e storico con
*Aggiorna inflazione e storico* nella pagina FIRE.

### Il ciclo annuale

1. Alla prima apertura l'app chiede **se si è già in FIRE**.
   * **Sì**: si sceglie il profilo di decumulo (sezione 1.2). Dopo il primo import con i prezzi aggiornati il
     FIRE parte con il valore attuale del portafoglio (data di inizio, capitale e spesa si possono
     correggere in Configurazione). L'IWR si può cambiare solo durante il primo anno.
   * **No**: l'app segue il portafoglio e la pagina FIRE spiega come iniziare. Si può premere **Inizia il
     FIRE** oppure scrivere in Configurazione la data di inizio, futura o passata (con una data passata
     serve anche il capitale iniziale). Quel giorno l'app chiede il profilo e un import fatto quel giorno
     o dopo: il suo valore diventa il capitale iniziale.
2. Durante l'anno l'app mostra la rata e cosa vendere. **Non sottrae nulla da sola**: i prelievi reali
   entrano con un nuovo import o modificando quantità e liquidità.
3. Durante l'anno si può importare quante volte si vuole, ad esempio dopo ogni prelievo o ribilanciamento. Gli
   import aggiornano posizioni, liquidità e pagina FIRE ma **non cambiano la revisione**: la spesa decisa
   resta quella fino all'anniversario.
4. **Il giorno dell'anniversario o dopo** serve un import (o un aggiornamento manuale di quantità e
   liquidità) e l'aggiornamento di inflazione e storico. All'apertura l'app lo chiede con una finestra che
   porta all'import Fideuram, all'import CSV o alla Configurazione. Un import del giorno prima non basta. La revisione
   si applica appena ci sono entrambi e usa il valore del portafoglio di quel momento: con un import una
   settimana dopo conta il valore di quel giorno. La data delle revisioni successive resta l'anniversario.

### Dove sono salvati i dati

Tutto sta in un file di testo `portfolio.ini` (posizioni, impostazioni, stato del metodo FIRE):

* macOS: `~/Library/Application Support/decumuloFire/portfolio.ini`
* Windows: `%APPDATA%\decumuloFire\portfolio.ini`
* Linux: `~/.local/share/decumulofire/portfolio.ini`
* oppure `./portfolio.ini` se presente nella cartella di avvio o il percorso nella variabile
  d'ambiente `DECUMULOFIRE_PORTFOLIO`.

Altre comodità: zoom dell'interfaccia (A− / A+, `Ctrl +` / `Ctrl −` / `Ctrl 0`) e tema chiaro/scuro, entrambi
ricordati tra un avvio e l'altro.

---

## 3. importFideuram: import dall'export Fideuram

**importFideuram** legge l'export del patrimonio scaricato dall'area clienti Fideuram
(gruppo Intesa Sanpaolo), di solito chiamato `patrimonio.xls`.

**Come si usa**: menu *File › Importa Fideuram…* (oppure il pulsante *Importa* e poi *Fideuram* nel
selettore), si sceglie il file con *Sfoglia…* (o si scrive il percorso) e si preme *Importa*. Se il file è
in `~/Downloads/patrimonio.xls` il percorso è già proposto. Su Windows e macOS il file si può anche
**trascinare sulla finestra**: si apre la finestra di import già compilata e l'import parte solo con
*Importa*, perché sostituisce il portafoglio. Su Linux il trascinamento non è disponibile e *Sfoglia…* usa
il portale del desktop (xdg-desktop-portal), presente su GNOME e KDE.

**Cosa legge**:

* formati `.xls`, `.xlsx` e anche i finti `.xls` che in realtà sono tabelle HTML,
* per ogni sezione del report trova la riga d'intestazione che contiene **ISIN** e riconosce le colonne
  *Descrizione/Titolo*, *ISIN*, *Quantità*, *Prezzo medio (PMC)* e *Prezzo di mercato*,
* importa ogni riga con un ISIN valido e quantità diversa da zero,
* la **liquidità** dalla riga *Liquidità* (o dalla somma delle righe *Conto* che la seguono),
* la **classe** di ogni titolo (Stock / Bond / BondGov / Gold, dove Gold comprende oro e materie prime) dal
  nome (es. *GOVT*, *BTP*, *TREASURY* → BondGov, *CORP*, *AGGREGATE*, *HIGH YIELD* e le obbligazioni di
  singole società → Bond, *GOLD*, *ORO*, *SILVER*, *ARGENTO*, *SOIA*, *PHYSICAL*, *ETC*,
  *COMMODITY*, *MATERIE PRIME* → Gold) e dalla sezione del report (es. *Obbligazioni*, *Titoli di Stato*).
  Il riconoscimento è per parola intera: *TESORO* e *GOLDMAN* non contano come oro. Restano azioni gli ETF
  sulle società minerarie (*MINERS*, *MINING*, *PRODUCERS*) e sull'uranio, mentre i prodotti su cripto
  (*BITCOIN*, *ETHEREUM*, *CRYPTO*) non sono materie prime. Una sezione del report conta come oro solo se
  il titolo contiene *ORO*, *GOLD*, *COMMODITY* o *MATERIE PRIME* (una sezione *ETF/ETC* non basta). Se la
  classificazione non è corretta si può cambiare in Configurazione.

Il portafoglio attuale viene **sostituito**, aliquote e impostazioni FIRE restano. Subito dopo l'import
l'app ricava i ticker Yahoo dagli ISIN e scarica i prezzi.

---

## 4. importCSV: import generico da CSV

Con una banca diversa da Fideuram si usa **importCSV**: un file CSV con una **riga di intestazione** e una riga
per ogni posizione. Menu *File › Importa CSV generico…* (o *Importa* e poi *CSV generico* nel selettore).
Il file si sceglie con *Sfoglia…* oppure, su Windows e macOS, si trascina sulla finestra: un file `.csv`
apre direttamente l'import CSV generico.

### Formato

```csv
nome;isin;ticker;tipo;quantita;pmc;prezzo
```

| Colonna    | Obbligatoria | Contenuto                                                                                  |
|------------|:------------:|--------------------------------------------------------------------------------------------|
| `nome`     | no           | descrizione dello strumento                                                                |
| `isin`     | sì*          | codice ISIN (12 caratteri)                                                                 |
| `ticker`   | sì*          | simbolo Yahoo Finance (es. `SWDA.MI`), se vuoto viene ricavato dall'ISIN                   |
| `tipo`     | no           | `Stock`, `Bond` (corporate), `BondGov` (titoli di Stato), `Gold` (vanno bene anche `Azioni`, `Bond corporate`, `Titoli di Stato`, `Oro`, `Materie prime`, `Commodity`, `ETC`), `Cash` = liquidità, se vuoto o non riconosciuto viene dedotto dal nome. Con un generico `Obbligazioni` il nome decide tra `Bond` e `BondGov` |
| `quantita` | **sì**       | numero di quote, per la riga `Cash` è l'importo in euro                                    |
| `pmc`      | no           | prezzo medio di carico (serve per utile e tasse), se vuoto = prezzo                        |
| `prezzo`   | no           | prezzo attuale, se vuoto lo scarica l'app da Yahoo Finance                                 |

\* per ogni riga serve almeno uno tra `isin` e `ticker` (meglio entrambi o almeno l'ISIN).

**Regole**:

* separatore `;` (consigliato) o `,`: viene riconosciuto dall'intestazione,
* numeri all'italiana (`82,40`) o all'inglese (`82.40`). Con il separatore `,` serve il punto per i
  decimali oppure il numero tra virgolette (`"82,40"`). **Niente separatore delle migliaia**
  (`25000`, non `25.000`),
* le colonne possono essere in qualsiasi ordine e i nomi non distinguono maiuscole/minuscole
  (sono accettati anche nomi inglesi: `name`, `quantity`, `price`, `type`…),
* le righe vuote e quelle che iniziano con `#` sono ignorate,
* la liquidità è una riga con `tipo` = `Cash` (o `Liquidità`) e l'importo in `quantita`, più righe Cash
  si sommano.

### Esempio di portafoglio generico

Il file [`esempi/portafoglio_esempio.csv`](esempi/portafoglio_esempio.csv) contiene un portafoglio di
esempio con ETF azionari, obbligazionari, oro e liquidità. Titoli e quantità servono solo a provare
l'import: **non è un consiglio di investimento** e non va riutilizzato come portafoglio reale.

```csv
nome;isin;ticker;tipo;quantita;pmc;prezzo
iShares Core MSCI World;IE00B4L5Y983;SWDA.MI;Stock;2500;82,40;
Vanguard FTSE All-World Acc;IE00BK5BQT80;VWCE.DE;Stock;1200;105,10;
iShares Core Euro Govt Bond;IE00B4WXJJ64;;BondGov;900;118,75;
Xtrackers II Eurozone Govt Bond 1C;LU0290355717;;BondGov;450;225,30;
Invesco Physical Gold;IE00B579F325;SGLD.MI;Gold;300;165,00;
Liquidità;;;Cash;25000;;
```

Due bond non hanno il ticker e nessuna riga ha il prezzo: l'app ricava i ticker dagli ISIN e scarica i
prezzi da sola. Si può provare subito senza toccare il proprio portafoglio:

```sh
DECUMULOFIRE_PORTFOLIO=/tmp/prova.ini ./decumulofire --import esempi/portafoglio_esempio.csv
```

---

## 5. Compilazione e avvio

Requisiti: [Rust](https://rustup.rs). Su macOS servono anche gli strumenti da riga di comando Apple
(`xcode-select --install`).

```sh
cargo build --release          # compila
cargo test                     # verifica regole di decumulo e import
./target/release/decumulofire  # avvia
```

App macOS (Apple Silicon) con icona, firmata ad-hoc, in `dist/decumuloFire.app`:

```sh
./macos/build-app.sh
```

### Release macOS, Windows e Linux

`release.sh` esegue i test e prepara in `dist/` i pacchetti da distribuire. Windows e Linux si compilano
da qualsiasi sistema con zig (cross-compilazione), il pacchetto macOS solo su un Mac:

```sh
cargo install cargo-zigbuild   # una volta sola, serve anche zig (brew install zig o ziglang.org)
./release.sh          # tutto quello che si può fare su questo sistema
./release.sh mac      # solo macOS (su Mac)
./release.sh win      # solo Windows
./release.sh linux    # solo Linux
```

Fuori dal Mac l'icona di Windows si prepara con Python e Pillow (`pip install pillow`).

| File in `dist/`                                 | Contenuto                                                        |
|-------------------------------------------------|------------------------------------------------------------------|
| `decumuloFire-<versione>-macos-arm64.zip`       | `decumuloFire.app` per Mac Apple Silicon (firma ad-hoc)          |
| `decumuloFire-<versione>-windows-x64.zip`       | `decumuloFire.exe` con icona, `LEGGIMI.txt`, README, licenza e CSV di esempio |
| `decumuloFire-<versione>-linux-x64.tar.gz`      | eseguibile `decumulofire` per Linux x64 (Wayland, glibc 2.31 o successiva), README, licenza e CSV di esempio |
| `SHA256SUMS-<versione>.txt`                     | impronte SHA-256 per verificare i download                       |

I pacchetti **non contengono il `portfolio.ini` di chi li crea** (lo script lo controlla). La versione si prende da
`Cargo.toml`. Su Windows l'eseguibile non è firmato: al primo avvio SmartScreen chiede conferma
(*Ulteriori informazioni › Esegui comunque*), i dati vanno in `%APPDATA%\decumuloFire\portfolio.ini`.
Su Linux serve una sessione Wayland e i dati vanno in `~/.local/share/decumulofire/portfolio.ini`.

Opzioni da riga di comando:

| Opzione                         | Effetto                                                                          |
|---------------------------------|----------------------------------------------------------------------------------|
| `--import <file>`               | importa all'avvio: `.csv` → importCSV, altrimenti importFideuram                 |
| `--check [--import <file>]`     | senza interfaccia: aggiorna prezzi e dati, stampa posizioni, revisione e piano di vendita |
| `--backtest`                    | stampa le tabelle del backtest dei profili (sezione 1.10)                         |

### Struttura del codice

| File                     | Contenuto                                                        |
|--------------------------|------------------------------------------------------------------|
| `src/main.rs`            | avvio, riga di comando, collegamento tra interfaccia e dati      |
| `src/fire.rs`            | regola di decumulo, profili, revisione annuale, piano di vendita, ribilanciamento |
| `src/backtest.rs`        | backtest dei profili sugli scenari della sezione 1.10             |
| `src/fire_ui.rs`         | pagina FIRE e dati di mercato per il metodo                      |
| `src/import_fideuram.rs` | **importFideuram**                                               |
| `src/import_csv.rs`      | **importCSV**                                                    |
| `src/portfolio.rs`       | modello del portafoglio e file `portfolio.ini`                   |
| `src/yahoo.rs`           | prezzi e storico da Yahoo Finance                                |
| `src/inflation.rs`       | inflazione HICP Italia dalla BCE                                 |
| `src/screenshot.rs`      | screenshot dell'interfaccia per le verifiche (`--screenshot`)    |
| `ui/app.slint`           | interfaccia                                                      |

## 6. Licenza

decumuloFire è software libero: si può redistribuire e modificare secondo i termini della
**GNU General Public License versione 3** pubblicata dalla Free Software Foundation oppure di una
versione successiva a scelta. Il testo completo è nel file [`LICENSE`](LICENSE).

Il programma è distribuito nella speranza che sia utile ma **senza alcuna garanzia**, nemmeno quella
implicita di commerciabilità o di idoneità a uno scopo particolare.
