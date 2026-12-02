//! A curated list of good books that are free to read online and made with
//! Quarto (checked 2026-12-02: each site has Quarto's markup). Books made
//! with bookdown (like Mastering Shiny and Tidy Modeling with R) aren't here
//! because the reader doesn't understand their HTML.

pub struct Entry {
    pub title: &'static str,
    pub authors: &'static str,
    pub publisher: &'static str,
    pub url: &'static str,
}

pub const BOOKS: &[Entry] = &[
    Entry {
        title: "Data Science at the Command Line (2e)",
        authors: "Jeroen Janssens",
        publisher: "O'Reilly",
        url: "https://dsatcl.jeroenjanssens.com/",
    },
    Entry {
        title: "R for Data Science (2e)",
        authors: "Hadley Wickham, Mine Çetinkaya-Rundel, and Garrett Grolemund",
        publisher: "O'Reilly",
        url: "https://r4ds.hadley.nz/",
    },
    Entry {
        title: "Python for Data Analysis (3e)",
        authors: "Wes McKinney",
        publisher: "O'Reilly",
        url: "https://wesmckinney.com/book/",
    },
    Entry {
        title: "R Packages (2e)",
        authors: "Hadley Wickham and Jennifer Bryan",
        publisher: "O'Reilly",
        url: "https://r-pkgs.org/",
    },
    Entry {
        title: "ggplot2: Elegant Graphics for Data Analysis (3e)",
        authors: "Hadley Wickham, Danielle Navarro, and Thomas Lin Pedersen",
        publisher: "Springer",
        url: "https://ggplot2-book.org/",
    },
    Entry {
        title: "Telling Stories with Data",
        authors: "Rohan Alexander",
        publisher: "CRC Press",
        url: "https://tellingstorieswithdata.com/",
    },
    Entry {
        title: "Introduction to Data Science",
        authors: "Rafael A. Irizarry",
        publisher: "CRC Press",
        url: "https://rafalab.dfci.harvard.edu/dsbook-part-1/",
    },
    Entry {
        title: "Introduction to Modern Statistics (2e)",
        authors: "Mine Çetinkaya-Rundel and Johanna Hardin",
        publisher: "OpenIntro",
        url: "https://openintro-ims.netlify.app/",
    },
    Entry {
        title: "Causal Inference in R",
        authors: "Malcolm Barrett, Lucy D'Agostino McGowan, and Travis Gerke",
        publisher: "",
        url: "https://www.r-causal.org/",
    },
    Entry { title: "Feature Engineering A-Z", authors: "Emil Hvitfeldt", publisher: "", url: "https://feaz-book.com/" },
    Entry {
        title: "Applied Machine Learning Using mlr3 in R",
        authors: "Bernd Bischl, Raphael Sonabend, Lars Kotthoff, and Michel Lang",
        publisher: "CRC Press",
        url: "https://mlr3book.mlr-org.com/",
    },
    Entry {
        title: "Deep Learning and Scientific Computing with R torch",
        authors: "Sigrid Keydana",
        publisher: "CRC Press",
        url: "https://skeydan.github.io/Deep-Learning-and-Scientific-Computing-with-R-torch/",
    },
    Entry {
        title: "Geocomputation with Python",
        authors: "Michael Dorman, Anita Graser, Jakub Nowosad, and Robin Lovelace",
        publisher: "CRC Press",
        url: "https://py.geocompx.org/",
    },
    Entry {
        title: "Data Visualization: A Practical Introduction",
        authors: "Kieran Healy",
        publisher: "Princeton University Press",
        url: "https://socviz.co/",
    },
    Entry {
        title: "What They Forgot to Teach You About R",
        authors: "Jennifer Bryan, Jim Hester, Shannon Pileggi, and E. David Aja",
        publisher: "",
        url: "https://rstats.wtf/",
    },
    Entry {
        title: "Tidy Design Principles",
        authors: "Hadley Wickham",
        publisher: "",
        url: "https://design.tidyverse.org/",
    },
];
