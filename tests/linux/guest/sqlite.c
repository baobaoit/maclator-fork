// Inserts, indexes, a join, grouping, updates and deletes in memory.
#include <stdio.h>
#include "sqlite3.h"

static int row(void *unused, int n, char **values, char **names) {
    for (int i = 0; i < n; i++) printf("%s ", values[i] ? values[i] : "-");
    puts("");
    return 0;
}

int main(void) {
    static const char *const statements[] = {
        "create table t(a integer primary key, b int, c text, d real); begin",
        "with recursive r(i) as (select 1 union all select i + 1 from r where i < 60000)"
        " insert into t select i, i * 7919 % 10007, 'row ' || (i * 31 % 997), i * 0.37 from r",
        "commit; create index tb on t(b); create index tc on t(c)",
        "select count(*), sum(b), round(avg(d), 4), max(c) from t where b between 100 and 8000",
        "select c, count(*), sum(b) from t group by c order by 3 desc, 1 limit 3",
        "select count(*) from t x join t y on x.b = y.a where y.c like '%9%'",
        "update t set d = d * 1.5 + b where a % 3 = 0; select round(sum(d), 3) from t",
        "delete from t where b % 5 = 0; select count(*) from t",
        "select sum(length(replace(c, 'row', 'x'))), group_concat(distinct b % 7) from t",
    };
    sqlite3 *db;
    int failed = sqlite3_open(":memory:", &db);
    for (int i = 0; !failed && i < (int)(sizeof statements / sizeof *statements); i++) {
        char *error = 0;
        failed = sqlite3_exec(db, statements[i], row, 0, &error);
        if (failed) printf("%s: %s\n", statements[i], error);
    }
    return failed;
}
