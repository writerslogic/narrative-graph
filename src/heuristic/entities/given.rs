//! Given names that English readers take for a man's or a woman's. Names used for both are left out.
//! This is the last resort, for when the text itself never says.

use crate::types::Gender;

/// The gender that a canonical ID's title or given name suggests.
pub(crate) fn gender(id: &str) -> Option<Gender> {
    let first = id.split('_').next()?;
    let listed = |names: &[&str]| names.binary_search(&first).is_ok();
    if listed(MASCULINE) {
        Some(Gender::Masculine)
    } else if listed(FEMININE) {
        Some(Gender::Feminine)
    } else {
        None
    }
}

const TITLES: &[&str] = &[
    "aunt",
    "baron",
    "baroness",
    "brother",
    "count",
    "countess",
    "dame",
    "duchess",
    "duke",
    "earl",
    "father",
    "king",
    "lady",
    "lord",
    "madam",
    "madame",
    "mademoiselle",
    "master",
    "miss",
    "monsieur",
    "mother",
    "mr",
    "mrs",
    "ms",
    "prince",
    "princess",
    "queen",
    "sir",
    "sister",
    "squire",
    "uncle",
];

/// Whether a lowercase word is a title rather than a name.
pub(crate) fn is_title(word: &str) -> bool {
    TITLES.contains(&word)
}

/// Whether a lowercase word is a given name by itself, so one mention is enough to name someone.
pub(crate) fn is_given_name(word: &str) -> bool {
    [MASCULINE, FEMININE]
        .iter()
        .any(|names| names.binary_search(&word).is_ok())
        && !TITLES.contains(&word)
}

#[rustfmt::skip]
const MASCULINE: &[&str] = &[
    "aaron", "abel", "abner", "abraham", "abram", "adam", "adolf", "adrian", "alan", "albert",
    "alec", "alexander", "alexandre", "alexei", "alfonso", "alfred", "algernon", "alistair",
    "allan", "allen", "alonzo", "aloysius", "alphonse", "alvin", "ambrose", "amos", "anatole",
    "anders", "andre", "andreas", "andrew", "andy", "angelo", "angus", "anselm", "anthony",
    "anton", "antonio", "antony", "archibald", "archie", "aristide", "arnold", "arthur", "asa",
    "atticus", "august", "augustine", "augustus", "austin", "aylmer", "barnabas", "barnaby",
    "barney", "baron", "bart", "bartholomew", "bartley", "basil", "ben", "benedict", "benito",
    "benjamin", "benny", "bernard", "bernardo", "bert", "bertram", "bertrand", "bill", "billy",
    "bob", "bobby", "boris", "bradley", "brandon", "brendan", "brian", "brother", "bruce",
    "bruno", "bryan", "burton", "byron", "caleb", "calvin", "carl", "carlo", "carlos", "carlton",
    "caspar", "cecil", "cedric", "cesar", "charles", "charley", "charlie", "chester",
    "christopher", "clarence", "clayton", "clement", "cleveland", "clifford", "clive", "clyde",
    "colin", "conrad", "constantine", "cornelius", "count", "craig", "curtis", "cuthbert",
    "cyril", "cyrus", "dan", "daniel", "danny", "darius", "dave", "david", "davy", "dean",
    "denis", "dennis", "derek", "desmond", "dexter", "dick", "diego", "dimitri", "dmitri",
    "dominic", "donald", "douglas", "duke", "duncan", "dustin", "dwight", "earl", "ebenezer",
    "ed", "eddie", "edgar", "edmond", "edmund", "eduard", "edward", "edwin", "egbert", "eli",
    "elias", "elijah", "elisha", "elliot", "elliott", "elmer", "emanuel", "emil", "emile",
    "emmanuel", "enoch", "enrico", "enrique", "ephraim", "eric", "ernest", "ernst", "erwin",
    "esteban", "ethan", "etienne", "eugene", "evan", "everett", "ezekiel", "ezra", "father",
    "federico", "felipe", "felix", "ferdinand", "fergus", "fernando", "floyd", "francesco",
    "francisco", "francois", "frank", "franklin", "franz", "fred", "freddie", "freddy",
    "frederic", "frederick", "fritz", "fyodor", "gareth", "gary", "gaston", "gavin", "geoffrey",
    "george", "gerald", "gerard", "gideon", "gilbert", "giles", "giovanni", "giuseppe", "godfrey",
    "gordon", "graham", "grant", "gregor", "gregory", "griffith", "grigory", "guido", "guillaume",
    "gunther", "gustav", "gustave", "guy", "hal", "hamish", "hank", "hans", "harold", "harry",
    "harvey", "hector", "heinrich", "henri", "henrik", "henry", "herbert", "hercules", "herman",
    "hermann", "hezekiah", "hiram", "homer", "horace", "horatio", "howard", "hubert", "hugh",
    "hugo", "humphrey", "ian", "ibrahim", "ignatius", "igor", "immanuel", "ira", "irving",
    "isaac", "isaiah", "ishmael", "israel", "ivan", "ivo", "jabez", "jack", "jackson", "jacob",
    "jacques", "jaime", "jake", "james", "jared", "jason", "jasper", "javier", "jed", "jefferson",
    "jeffrey", "jem", "jeremiah", "jeremy", "jerome", "jerry", "jim", "jimmy", "joachim", "job",
    "joe", "joel", "johan", "johann", "john", "johnnie", "johnny", "jon", "jonah", "jonas",
    "jonathan", "jorge", "jose", "josef", "joseph", "joshua", "josiah", "juan", "jules", "julian",
    "julien", "julio", "julius", "jurgen", "justin", "karl", "keith", "kenneth", "kevin", "king",
    "klaus", "konrad", "konstantin", "kurt", "lambert", "lancelot", "larry", "laurence",
    "laurent", "lawrence", "lazarus", "leander", "lemuel", "leo", "leon", "leonard", "leonardo",
    "leopold", "leroy", "lester", "levi", "lewis", "liam", "lionel", "llewellyn", "lloyd", "lord",
    "lorenzo", "louis", "lucas", "lucian", "lucien", "lucius", "ludwig", "luigi", "luis", "luke",
    "luther", "lyman", "magnus", "malcolm", "manfred", "manuel", "marc", "marcel", "marco",
    "marcus", "mario", "mark", "marmaduke", "marshall", "martin", "marvin", "mathew", "matt",
    "matthew", "matthias", "maurice", "max", "maxim", "maximilian", "melvin", "merlin", "michael",
    "michel", "miguel", "mike", "mikhail", "miles", "milton", "mitchell", "monsieur", "mordecai",
    "moritz", "morris", "mortimer", "moses", "mr", "mustafa", "nat", "nathan", "nathaniel", "ned",
    "neil", "nelson", "nicholas", "nick", "nicolas", "nigel", "nikolai", "noah", "norman",
    "obadiah", "octavius", "oliver", "omar", "orlando", "orville", "oscar", "oswald", "otis",
    "otto", "owen", "pablo", "paolo", "patrick", "paul", "pavel", "pedro", "perceval", "percival",
    "percy", "pete", "peter", "petr", "phil", "philip", "philippe", "phillip", "phineas",
    "pierre", "piers", "prince", "pyotr", "quentin", "rafael", "ralph", "ramon", "randall",
    "randolph", "raoul", "raphael", "raymond", "reginald", "rene", "reuben", "rex", "ricardo",
    "richard", "rick", "robert", "roberto", "roderick", "rodion", "rodney", "roger", "roland",
    "rolf", "roman", "ronald", "ross", "rowland", "roy", "rudolf", "rudolph", "rufus", "rupert",
    "russell", "sam", "sammy", "sampson", "samson", "samuel", "saul", "scott", "sean",
    "sebastian", "septimus", "serge", "sergei", "seth", "seymour", "sherlock", "siegfried",
    "sigmund", "silas", "silvio", "simeon", "simon", "sinclair", "sir", "solomon", "stanislaus",
    "stanley", "stefan", "stephan", "stephen", "steve", "steven", "stewart", "stuart",
    "sylvester", "tad", "ted", "teddy", "terence", "thaddeus", "theo", "theobald", "theodore",
    "theophilus", "thomas", "timothy", "titus", "tobias", "toby", "todd", "tom", "tomas", "tommy",
    "tony", "tristram", "ulysses", "uncle", "vasily", "vernon", "victor", "vincent", "virgil",
    "vladimir", "wallace", "walter", "warren", "washington", "wesley", "wilbur", "wilfred",
    "wilhelm", "will", "willard", "william", "willy", "winston", "wolfgang", "woodrow", "xavier",
    "yuri", "zachariah", "zachary", "zeke",
];

#[rustfmt::skip]
const FEMININE: &[&str] = &[
    "abby", "abigail", "ada", "adela", "adelaide", "adele", "adeline", "adriana", "agatha",
    "agnes", "aileen", "alberta", "alexandra", "alexandria", "alice", "alicia", "alison", "alma",
    "althea", "amanda", "amelia", "amy", "anastasia", "angela", "angelica", "angelina",
    "angeline", "anita", "ann", "anna", "annabel", "annabelle", "anne", "annette", "annie",
    "antoinette", "antonia", "arabella", "ariadne", "audrey", "augusta", "aunt", "aurelia",
    "aurora", "barbara", "baroness", "beatrice", "beatrix", "becky", "belinda", "bella", "belle",
    "berenice", "bernadette", "bertha", "bess", "bessie", "beth", "betsey", "betsy", "bettina",
    "betty", "beulah", "blanche", "bonnie", "brenda", "bridget", "bronwen", "camilla", "candace",
    "carla", "carlotta", "carmen", "carol", "carolina", "caroline", "carrie", "cassandra",
    "catalina", "catharine", "catherine", "cathy", "cecilia", "cecily", "celeste", "celestine",
    "celia", "celine", "charity", "charlotte", "chloe", "christabel", "christiana", "christina",
    "christine", "clara", "clarice", "clarissa", "claudia", "clementina", "clementine",
    "cleopatra", "clotilde", "colette", "constance", "consuelo", "cora", "cordelia", "corinne",
    "cornelia", "countess", "cressida", "cynthia", "daisy", "dame", "daphne", "darlene",
    "deborah", "deirdre", "delia", "delilah", "della", "delphine", "denise", "desdemona", "diana",
    "diane", "dinah", "dolores", "dora", "doreen", "doris", "dorothea", "dorothy", "duchess",
    "dulcie", "edith", "edna", "edwina", "effie", "eileen", "elaine", "eleanor", "eleanora",
    "elena", "elinor", "elisa", "elisabeth", "eliza", "elizabeth", "ella", "ellen", "elsa",
    "elsie", "elspeth", "elvira", "emilia", "emily", "emma", "emmeline", "enid", "ernestine",
    "esmeralda", "estella", "estelle", "esther", "ethel", "etta", "eudora", "eugenia", "eugenie",
    "eunice", "euphemia", "eva", "evangeline", "eve", "evelina", "evie", "faith", "fanny",
    "faustina", "fay", "felicia", "felicity", "fiona", "flora", "florence", "flossie", "frances",
    "francesca", "francoise", "freda", "frederica", "frieda", "gabriella", "gabrielle",
    "genevieve", "georgette", "georgia", "georgiana", "georgina", "geraldine", "germaine",
    "gertrude", "gilda", "gillian", "gina", "giselle", "gladys", "glenda", "gloria", "grace",
    "gracie", "greta", "gretchen", "griselda", "guinevere", "gwen", "gwendolen", "gwendolyn",
    "hannah", "harriet", "harriett", "hattie", "hazel", "heather", "hedda", "hedwig", "heidi",
    "helen", "helena", "helene", "heloise", "henrietta", "henriette", "hephzibah", "hermia",
    "hermine", "hermione", "hester", "hetty", "hilda", "hildegarde", "honora", "hope", "hortense",
    "hyacinth", "ianthe", "ida", "imogen", "imogene", "ines", "inez", "ingrid", "irene", "iris",
    "irma", "isabel", "isabella", "isabelle", "isadora", "isolde", "ivy", "jacqueline", "jane",
    "janet", "janice", "jeanette", "jeanne", "jemima", "jennie", "jennifer", "jenny", "jessamine",
    "jessica", "jill", "joan", "joanna", "joanne", "jocelyn", "johanna", "josephine", "josie",
    "joy", "joyce", "juana", "juanita", "judith", "judy", "julia", "juliana", "julie", "juliet",
    "justine", "karen", "kate", "katerina", "katharine", "katherine", "kathleen", "kathryn",
    "kathy", "katie", "katrina", "kitty", "lady", "laura", "laurel", "lavinia", "lena", "lenore",
    "leonora", "leticia", "letitia", "lettice", "letty", "lila", "lilian", "lilias", "lilith",
    "lillian", "lily", "linda", "lisa", "lisbeth", "lisette", "livia", "liza", "lizzie", "lois",
    "lola", "lorna", "lorraine", "lottie", "louisa", "louise", "lucia", "lucie", "lucilla",
    "lucille", "lucinda", "lucretia", "lucy", "luisa", "lulu", "lydia", "mabel", "madame",
    "madeleine", "madeline", "mademoiselle", "madge", "magdalen", "magdalena", "maggie", "maisie",
    "malvina", "mamie", "marcella", "marcia", "margaret", "margarita", "margery", "margot",
    "marguerite", "maria", "marian", "mariana", "marianne", "marie", "marietta", "marilla",
    "marilyn", "marina", "marjorie", "marta", "martha", "mary", "maryanne", "mathilda",
    "mathilde", "matilda", "mattie", "maud", "maude", "maureen", "mavis", "maxine", "melanie",
    "melinda", "melissa", "mercedes", "mercy", "mildred", "millicent", "millie", "mimi", "mina",
    "minerva", "minna", "minnie", "mira", "miranda", "miriam", "miss", "moira", "mollie", "molly",
    "mona", "monica", "mother", "mrs", "ms", "muriel", "myra", "myrtle", "nadia", "nan", "nancy",
    "nannie", "naomi", "nastasya", "natalia", "natalie", "natasha", "nell", "nellie", "nelly",
    "netta", "nettie", "nina", "nora", "norah", "noreen", "norma", "octavia", "odette", "olga",
    "olive", "olivia", "olympia", "ophelia", "oriana", "ottilie", "pamela", "pansy", "patience",
    "patricia", "paula", "paulina", "pauline", "pearl", "peggy", "penelope", "perdita",
    "petronella", "phoebe", "phyllis", "polly", "pollyanna", "portia", "princess", "priscilla",
    "prudence", "queen", "rachel", "ramona", "rebecca", "regina", "rhoda", "rita", "roberta",
    "rosa", "rosabel", "rosalie", "rosalind", "rosaline", "rosamond", "rosamund", "rosanna",
    "rose", "rosemary", "rosetta", "rosie", "rosina", "rowena", "roxana", "ruby", "ruth",
    "sabina", "sabrina", "sadie", "sally", "salome", "samantha", "sandra", "sara", "sarah",
    "selina", "selma", "seraphina", "serena", "sharon", "sheila", "sibyl", "sister", "sofia",
    "sonia", "sonya", "sophia", "sophie", "sophronia", "stella", "stephanie", "sue", "susan",
    "susanna", "susannah", "susie", "suzanne", "sybil", "sylvia", "tabitha", "tamara", "tatiana",
    "tess", "tessa", "thea", "thelma", "theodora", "theresa", "therese", "thomasina", "tilda",
    "tillie", "tina", "ursula", "valerie", "vanessa", "vera", "veronica", "victoria", "vida",
    "viola", "violet", "violetta", "virginia", "vivien", "wanda", "wendy", "wilhelmina",
    "winifred", "winnie", "yolanda", "yvette", "yvonne", "zelda", "zenobia", "zoe", "zora",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_sorted_and_never_disagree() {
        for names in [MASCULINE, FEMININE] {
            assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        }
        assert!(MASCULINE
            .iter()
            .all(|name| FEMININE.binary_search(name).is_err()));
        assert_eq!(gender("mrs_hall"), Some(Gender::Feminine));
        assert_eq!(gender("robin_hood"), None);
    }
}
