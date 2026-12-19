# English lexicon for `pos::tag`, written by hand for this crate (no third-party word list).
#
# `@ TAG [TAG ...] [:FLAGS]` opens a class; the words after it, until the next header, take it.
# The first tag is the default and the rest are tags context may choose. Words are lowercase with
# ASCII apostrophes and appear once in the file. Flags describe the verb or noun reading:
# B base verb P past tense N past participle G -ing form S third person -s
# L plural noun D comparative or superlative C keeps its tag when capitalized mid-sentence
# A class with VERB and no verb-form flag is a base form. Regular inflections (-s, -ed, -ing, -er,
# -est, -ly) are found by stripping the suffix and looking up the stem.

# ---------------------------------------------------------------- function words

@ DET
the a an every each some any another either neither both all

@ DET PRON
this these those

@ PRON DET
what which whatever whichever

@ PRON
me my mine myself you your yours yourself yourselves he him his himself she her hers herself
it its itself we us our ours ourselves they them their theirs themselves oneself thou thee thy
thine ye y'all 'em who whom whose whoever whomever someone somebody something anyone anybody
anything everyone everybody everything nobody nothing none

@ PRON :C
i

@ PROPN
monday tuesday wednesday thursday friday saturday sunday january february april june july
september october november december

@ SCONJ PRON DET
that

@ ADV PRON
there

@ ADP
of in on at from with into onto upon for by through during toward towards despite among amongst
amid amidst via per versus vs except unlike within against between throughout off up down out
over under aboard atop alongside beside

@ ADP ADV
'bout 'round
inside outside around behind above below underneath beneath beyond along across past round
besides about

@ ADP SCONJ ADV
before after since until till

@ ADP SCONJ
without than

@ SCONJ ADP ADV
as

@ ADP VERB SCONJ
like

@ ADP ADV ADJ
near

@ ADP PART
to

@ CCONJ
and or nor but plus

@ ADV CCONJ
yet

@ ADV SCONJ
so once

@ SCONJ
'cause 'til
if whether because although unless whereas lest whilst

@ SCONJ ADV
though

@ SCONJ NOUN
while

@ AUX
would shall should could 'll 'd ca wo sha ai ought am is are was were be been being 're 'm

@ AUX PROPN
may

@ AUX NOUN
will can might must

@ AUX VERB
have has had having 've do does did

@ VERB :G
doing

@ VERB :N
done

@ PART
not n't

@ AUX PART PRON
's

@ INTJ
oh ah aha um uh umm uhh erm hmm hm mm yeah yep yup nope nah hey hi hello goodbye bye please
wow alas ouch oops whoa shh huh ugh ow amen bravo gosh golly jeez ahem phew hurray hooray

@ INTJ ADJ
okay ok

@ INTJ
yes

@ DET INTJ ADV
no

@ ADV INTJ ADJ
well

@ NUM
zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen
sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred
thousand million billion trillion

# ---------------------------------------------------------------- adverbs

@ ADV
very too quite rather almost also just ever never always often sometimes seldom again already
soon now then here away back together apart aside ahead abroad indeed instead perhaps maybe twice
thrice ago else otherwise however therefore thus hence moreover anyway anyhow somehow somewhere
anywhere everywhere nowhere elsewhere upstairs downstairs downtown overseas outdoors indoors
forward forwards backward backwards onward onwards afterward afterwards meanwhile nevertheless
nonetheless furthermore likewise altogether sideways overhead sometime someday hither thither
yonder forth aloud alike anew astray awhile beforehand downward downwards upward upwards inward
inwards outward outwards homeward homewards how when where why whence wherever whenever whereupon
o'clock

@ ADV ADJ
alone overnight

@ ADV NOUN
home

@ NOUN
today tonight tomorrow yesterday

# ---------------------------------------------------------------- adjectives

@ ADJ :D
better best worse worst further furthest farther farthest elder eldest

@ ADJ ADV
more most less least much late early fast hard high low deep long straight wide loud daily
weekly monthly yearly nightly hourly direct sharp tight fine kindly likely only even still enough
far pretty later earlier sooner

@ ADJ
many few several such same other first third fourth fifth sixth seventh eighth ninth
tenth eleventh twelfth twentieth hundredth thousandth next

@ NOUN
others

@ ADJ ADV NOUN
last

@ ADJ NOUN ADV
right

@ VERB ADJ NOUN :PN
left

@ ADJ
frank utter extreme immediate absolute definite desperate ultimate accurate adequate proper
severe bright distinct formal slight sole

@ ADJ NOUN
grave

@ ADJ VERB
deliberate moderate

@ ADJ :C
english french german spanish italian portuguese chinese japanese russian american british irish
scottish welsh greek roman dutch swedish norwegian danish polish indian african european asian
mexican canadian australian egyptian arab arabic jewish christian catholic protestant muslim
hindu buddhist korean turkish persian latin

@ ADJ
good bad big small large little old new young short tall great easy difficult hot dim dirty
full heavy thin thick shallow quick dull rich poor strong weak busy happy sad angry glad sorry
afraid alive asleep aware able unable ready sure certain possible impossible real true false
wrong sick ill nice cruel gentle silent wild strange odd weird familiar common rare usual unusual
normal simple plain fancy beautiful ugly lovely handsome dear cheap expensive safe dangerous
important main whole entire single total special particular public private local foreign
national natural social human personal political economic legal medical physical mental moral
royal ancient modern recent current former latter previous future red blue green yellow black
white brown grey gray pink purple pale golden huge tiny enormous vast massive immense rough soft
sticky fresh rotten ripe raw sweet sour salty spicy proud jealous nervous anxious curious eager
fond grateful guilty honest innocent lonely lucky polite rude shy brave bold crazy mad silly stupid
clever smart wise foolish dead naked bare blind deaf lame fat slim slender skinny plump flat
crooked steep sudden gradual constant frequent occasional regular distant remote nearby hollow
solid firm loose stiff numb sore weary sleepy hungry thirsty friendly lively deadly elderly costly
holy jolly curly chilly unlikely orderly cowardly heavenly worldly stately sly bloody muddy dusty
misty foggy rainy sunny windy snowy stormy cloudy icy frosty shady sandy rocky grassy leafy hairy
furry shaggy bony greasy oily filthy messy tidy neat shiny glossy silky gloomy cheerful hopeful
careful careless useful useless helpless hopeless endless harmless restless breathless senseless
pointless countless nameless faceless shapeless speechless thoughtless heartless fearless
worthless wonderful awful terrible horrible dreadful fearful painful peaceful powerful graceful
thankful playful skilful skillful faithful famous serious obvious various generous
precious delicious gorgeous ridiculous mysterious glorious furious tremendous active passive
positive negative attractive effective aggressive sensitive decisive impressive creative exclusive
responsible visible invisible incredible edible flexible sensible comfortable uncomfortable
reasonable remarkable valuable available suitable miserable vulnerable capable probable inevitable
honorable honourable desirable acceptable portable notable stable humble noble subtle middle idle
fragile hostile agile sterile docile futile volatile mobile juvenile tactile versatile fertile
feeble actual mutual casual visual sexual annual manual central final loyal vital fatal mortal
brutal digital crucial official partial initial essential substantial influential confidential
critical typical magical logical practical tropical classical musical vertical identical chemical
technical historical cynical comical clinical ethical mechanical electrical biblical basic tragic
electric dramatic romantic classic exotic gigantic frantic majestic poetic pathetic sympathetic
athletic artistic realistic organic heroic ironic chronic toxic epic civic gothic arctic absent
decent violent efficient sufficient different excellent intelligent obedient prominent
permanent urgent apparent transparent evident confident independent dependent fluent pleasant
elegant brilliant arrogant ignorant vacant abundant relevant dominant significant reluctant
pregnant vibrant defiant hesitant tolerant blatant gallant poignant grim keen mere
vague vivid stark bleak brisk crisp damp dense dizzy drowsy dumb eerie faint fierce frail glum grand
harsh hoarse hearty humid hasty jagged lush meek mild mute nimble pure queer rash rigid
rosy rusty sacred scarce shrewd sincere sleek snug sober solemn sombre somber sparse stout
sturdy sullen swift tender tense thorough timid tough trim vain wary wicked wretched
wooden woolen woollen naive brief broad cosy cozy coarse cunning clumsy cranky creepy cute daring
dainty deft dire dreary frugal giddy grumpy gaunt hefty jaunty
juicy lazy lofty lousy merry modest moist muted nasty nervy noisy nosy obscure petty plucky pompous
pricey prim prissy puny quaint rapid rotund rowdy ruddy savage scrawny shabby
sheer shrill smug soggy spry squat stale steady stingy stocky stray strict
sunken supple surly tacky tart tasty tepid terse thrifty timely tipsy touchy tricky trusty
uneasy unkind upright vile wavy wealthy wee wiry witty wobbly woeful
worthy zany alert ample apt astute austere awkward balmy bashful bland blunt bogus bossy brittle
bulky burly callous candid carefree chubby civil coy crafty crude curt dapper demure dingy
dismal dowdy dusky earnest eminent erratic exact fickle fiery flimsy fluffy fussy
genuine ghastly glib gaudy hardy haughty hazy hideous hilly humane husky illegal irate
jovial lavish lethal listless lucid lukewarm meager meagre mellow mighty murky naughty needy
nifty oblong obsolete ornate pallid peculiar pensive perky placid plush prudent rancid
rapt ravenous rustic sane scant scenic serene sheepish shoddy skeptical sketchy sloppy
sluggish smoky snide spiteful spooky squeamish stern stuffy sultry sunlit swampy taut
tedious testy thorny tranquil trivial unruly urban verbal vocal wan wanton whimsical
wry

@ ADJ NOUN
general second cold dark kind fair bitter blank chief cool equal giant gold lower major minor native
patient plastic present silver stone quiet calm square orange chocolate cream crystal
liquid adult female male individual criminal rival professional original standard average
ideal perfect plenty

@ ADJ VERB :PN
tired scared worried surprised excited interested bored pleased frightened annoyed amused confused
delighted disappointed embarrassed exhausted satisfied shocked terrified thrilled married drunk
determined relieved puzzled startled stunned astonished amazed alarmed horrified convinced
ashamed concerned dressed injured wounded crowded detailed experienced talented skilled armed
closed lost broken hidden

@ ADJ VERB
lean warm spare own close live
open clean clear free dry slow smooth narrow upset complete correct separate content secure
tame wet empty

# ---------------------------------------------------------------- verbs

# Irregular past tenses.
@ VERB :P
arose awoke bore became began blew broke chose came drank drove ate fell flew forbade forgot
forgave froze gave went grew hid knew mistook overcame rode rang ran sang sank shook shrank slew
smote spoke sprang stole stank strode strove swore swam took tore threw trod undertook woke wore
wove withdrew wrote

@ VERB NOUN :P
saw bit rose

# Irregular past participles.
@ VERB :N
arisen awoken borne born beaten begun bitten blown chosen drawn driven eaten fallen flown
forbidden forgotten forgiven frozen gotten given gone grown known lain mistaken proven ridden
risen rung seen sewn shaken shown shrunk slain smitten spoken sprung stolen stunk stridden
stricken striven sworn swollen swum taken torn thrown trodden undertaken woken worn woven
withdrawn written

# Irregular forms that are both past tense and past participle.
@ VERB :PN
bent bled bred brought built burnt bought caught clung crept dealt dug dreamt dwelt fed felt
fought found fled flung hung heard held kept knelt laid led leant leapt learnt lent lit made meant
met paid said sought sold sent shone slept slid slung sped spent spilt spun spat stood stuck stung
strung swept swung taught told thought understood wept won wrung got

@ NOUN VERB :PN
ground wound

@ VERB NOUN :PN
shot

@ VERB :BPN
put let shut hurt quit rid slit thrust read

@ VERB NOUN :BPN
cut set hit cost cast bet spread split burst shed

@ VERB :BN
come become overcome

@ VERB NOUN :BN
run

@ VERB :BP
lay

@ VERB NOUN :BP
beat

# Base forms used only as verbs.
@ VERB
accept achieve add admire admit adopt advise afford agree allow announce annoy apologize apologise
appear apply appreciate approve argue arise arrange arrive ask assume attach avoid bake
bathe beg begin behave believe belong bend bind bite bleed blink blow borrow bother bounce breathe
breed bring build bury buy calculate carry catch celebrate chase cheat chew choke choose chop clap
cling collapse collect comb compare compete complain concentrate confess confirm confuse connect
consider consist contain continue convince cough creep create crush cure dare decide declare
decorate defend deliver deny depend describe deserve destroy determine develop die dig disagree
disappear discover discuss dislike divide drag drown dwell earn eat educate embarrass employ
enable encourage enjoy enter examine excite excuse exist expand expect explain explode explore fade
fail fasten fetch fill finish flee fling forbid forget forgive freeze frighten gather get give go
grab grasp greet grind groan grow happen hang heal hear hesitate hide hurry identify ignore
imagine impress improve include inform insist intend interrupt introduce invent invite involve
jog join kill kneel knit know leap learn lend lick listen lose make manage marry mean meet melt
mend mourn mumble obey observe obtain occur owe pat peel peep perform permit persuade pinch possess
pour practise pray preach prefer prepare preserve pretend prevent produce protect provide prove
punish raise realize realise recall receive recognize recognise recommend reduce refuse reject
rejoice relax rely remain remember remind remove repeat replace require resist retire reveal rinse
rob rub satisfy say scatter scold scrape see seek seem seize sell send serve settle sew shake
shave shine shiver shrink sing sit slay smite sneeze snore solve speak spend spill spit spoil
squeeze starve steal steer stink stir stitch stride strive stumble succeed suck suffer suggest
suppose surround swear sweep swell swim take teach tease tell tempt thank thaw think throw tickle
tread tremble trot tug understand undertake undress unfasten unite unlock unpack vanish wail wake
wander warn weave weep weigh whip whirl win wipe withdraw wobble wring write yawn zoom stare
glance murmur whisper nod shrug sigh frown grin laugh smile kiss hug kick scream shout cry yell
sob sniff wink blush gasp mutter nudge reply

# Base forms used as verbs and nouns, verb first.
@ VERB NOUN
look turn walk push pull break fall rise drop jump climb ride drive dance wave wash cover crash
call answer talk play move start stop help hope need want care use wish wonder worry wait watch
visit travel trust try reach rush pass pick press promise lock knock lift miss offer pack pause
roll sail search sip slip snap spell spin stand stay stretch stroke struggle study support suspect
tap tie touch treat guess claim attack attempt check cook cross drink fight sleep swing show bear
tear deal feed lead hold leave sink slide stick sting strike escape delay demand dress fly float
flood flow guard guide handle smell glow flash hum bow grip hunt sway swap twist tremor
fix fit gaze glare limp scratch splash squeal shriek stamp whistle wrap yank
crawl creak drip echo hiss howl pant rattle roar rustle sneer snort sputter
stagger stroll thud thump tiptoe tumble wince

# Base forms used as nouns and verbs, noun first.
@ NOUN VERB
water fire rain snow storm wind paint park plan plant point place order love end form fear land
race record report request repair rest shop sign signal smoke sound spot step store supply
surprise switch taste test tip trade train trap trick trip trouble type waste work wreck hand head
face eye mind matter name note number process question control cause change interest damage
murder book ring spring string dream rock iron nail milk dust shelter judge hammer joke


@ NOUN ADJ VERB
light

# ---------------------------------------------------------------- nouns the suffix rules misread

@ NOUN
stranger thing king wing evening morning ceiling wedding pudding darling sibling clothing lightning
stocking earring awning bed sled seed weed deed hatred news series species chaos lens bus gas
glass grass class canvas atlas alias virus status bonus focus campus census chorus circus crisis
basis analysis thesis axis oasis tennis physics mathematics politics family butterfly dragonfly
firefly belly jelly ally rally lily folly assembly anomaly monopoly valley holly gully summer
winter autumn letter dinner corner forest chest guest harvest
