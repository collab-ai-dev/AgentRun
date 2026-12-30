//! The statements both backends send, rendered once from the declared tables. A backend says how
//! it spells a placeholder and a list, and runs the text; every operation of [`Tx`] is written here
//! over that.
//!
//! A list is one bound value, whatever its length, so an operation over many rows is one statement
//! with one text: its cost in round trips does not grow with the list.

use super::{Access, Cond, Horizon, Lock, Order, Row, Select, Tx, Value};
use crate::error::Result;
use crate::schema::{Column, ColumnType, Partial, STAMPED, Table, TableDef};

/// How a backend spells what the two spell differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialect {
    Postgres,
    Sqlite,
}

/// One bound value of a statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Param {
    One(Value),
    List(Vec<Value>),
}

/// What a backend does itself: runs a statement, and answers for the transaction's clock and
/// stamps.
pub(super) trait Engine {
    fn dialect(&self) -> Dialect;
    fn access(&self) -> Access;
    fn now_ms(&mut self) -> Result<i64>;
    fn stamp(&mut self) -> Result<i64>;
    fn horizon(&mut self) -> Result<Horizon>;
    fn new_epoch(&mut self) -> Result<String>;
    /// The statements this transaction has sent.
    fn statements(&self) -> u64;
    /// Runs a statement; the rows it changed.
    fn execute(&mut self, sql: &str, params: &[Param]) -> Result<u64>;
    /// Runs a query whose columns are of `types`, in order.
    fn rows(
        &mut self,
        sql: &str,
        params: &[Param],
        types: &[ColumnType],
    ) -> Result<Vec<Vec<Value>>>;
    /// Hands the rows of a query over the whole of `table` to `visit`, a few at a time.
    fn stream(
        &mut self,
        table: Table,
        sql: &str,
        types: &[ColumnType],
        visit: &mut dyn FnMut(Vec<Value>) -> Result<()>,
    ) -> Result<()>;
    /// [`Tx::load`].
    fn load_rows(&mut self, table: Table, rows: &[Row]) -> Result<()>;
    /// Runs one insert text for each of `rows`; the rows it wrote.
    fn insert_rows(&mut self, table: Table, rows: &[Row], taken: Taken) -> Result<u64>;
    /// [`Tx::raise`] of a list that is not empty.
    fn raise_rows(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Value, i64)],
    ) -> Result<u64>;
}

/// What an insert does with a row whose key is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    /// It leaves the row that is there.
    Leave,
    /// It writes the new one in its place.
    Replace,
}

impl Taken {
    /// The end of an insert into `def`.
    pub(super) fn text(self, def: &TableDef) -> String {
        if self == Taken::Leave {
            return "ON CONFLICT DO NOTHING".to_owned();
        }
        let sets: Vec<String> = inserted(def)
            .filter(|(_, column)| !def.key.contains(&column.name))
            .map(|(_, column)| format!("{0} = excluded.{0}", column.name))
            .collect();
        format!(
            "ON CONFLICT ({}) DO UPDATE SET {}",
            def.key.join(", "),
            sets.join(", ")
        )
    }
}

/// The highest stamp any row of a feed holds; null where there is none.
pub(super) fn highest_stamp() -> String {
    let each = STAMPED.map(|(table, column, rows)| {
        format!(
            "SELECT max({column}) AS stamp FROM {}{rows}",
            table.def().name
        )
    });
    format!(
        "SELECT max(stamp) FROM ({}) AS held",
        each.join(" UNION ALL ")
    )
}

/// An epoch nothing had before.
pub(super) fn drawn_epoch() -> String {
    uuid::Uuid::now_v7().simple().to_string()
}

fn sql_type(dialect: Dialect, ty: ColumnType) -> &'static str {
    match (dialect, ty) {
        (Dialect::Postgres, ColumnType::Int) => "BIGINT",
        (Dialect::Postgres, ColumnType::Text) => "TEXT COLLATE \"C\"",
        (Dialect::Postgres, ColumnType::Serial) => "BIGINT GENERATED ALWAYS AS IDENTITY",
        (Dialect::Sqlite, ColumnType::Int) => "INTEGER",
        (Dialect::Sqlite, ColumnType::Text) => "TEXT",
        // AUTOINCREMENT, or the number of the newest row is drawn again once that row is gone.
        (Dialect::Sqlite, ColumnType::Serial) => "INTEGER PRIMARY KEY AUTOINCREMENT",
    }
}

fn partial_text(partial: &Partial) -> String {
    match partial {
        Partial::Equals(c, v) => format!("{c} = {v}"),
        Partial::EqualsText(c, v) => format!("{c} = '{v}'"),
        Partial::DiffersText(c, v) => format!("{c} <> '{v}'"),
        Partial::NotNull(c) => format!("{c} IS NOT NULL"),
    }
}

/// The definitions of one table: the table, then each index.
pub(super) fn create_statements(dialect: Dialect, def: &TableDef) -> Vec<String> {
    let mut parts: Vec<String> = def
        .columns
        .iter()
        .map(|c| {
            format!(
                "{} {}{}",
                c.name,
                sql_type(dialect, c.ty),
                if c.nullable { "" } else { " NOT NULL" }
            )
        })
        .collect();
    let numbered = def.columns.iter().any(|c| c.ty == ColumnType::Serial);
    if !(numbered && dialect == Dialect::Sqlite) {
        parts.push(format!("PRIMARY KEY ({})", def.key.join(", ")));
    }
    for fk in def.foreign_keys {
        let target = fk.table.def();
        parts.push(format!(
            "FOREIGN KEY ({}) REFERENCES {} ({}) DEFERRABLE INITIALLY IMMEDIATE",
            fk.columns.join(", "),
            target.name,
            target.key.join(", ")
        ));
    }
    for check in def.checks {
        parts.push(format!("CHECK ({})", check.condition()));
    }
    let strict = match dialect {
        Dialect::Postgres => "",
        Dialect::Sqlite => " STRICT",
    };
    let mut out = vec![format!(
        "CREATE TABLE {} ({}){strict}",
        def.name,
        parts.join(", ")
    )];
    for index in def.indexes {
        let partial = index
            .partial
            .as_ref()
            .map_or_else(String::new, |p| format!(" WHERE {}", partial_text(p)));
        out.push(format!(
            "CREATE {}INDEX {} ON {} ({}){partial}",
            if index.unique { "UNIQUE " } else { "" },
            index.name,
            def.name,
            index.columns.join(", "),
        ));
    }
    out
}

pub(super) fn columns(def: &TableDef) -> String {
    let names: Vec<&str> = def.columns.iter().map(|c| c.name).collect();
    names.join(", ")
}

/// The columns an insert names: the database numbers the others.
pub(super) fn inserted(def: &TableDef) -> impl Iterator<Item = (usize, &Column)> {
    def.columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.ty != ColumnType::Serial)
}

fn types(def: &TableDef) -> Vec<ColumnType> {
    def.columns.iter().map(|c| c.ty).collect()
}

/// A statement under construction: its text and what it binds.
struct Text {
    dialect: Dialect,
    sql: String,
    params: Vec<Param>,
}

impl Text {
    fn new(dialect: Dialect, sql: impl Into<String>) -> Self {
        Text {
            dialect,
            sql: sql.into(),
            params: Vec::new(),
        }
    }

    fn bind(&mut self, param: Param) {
        self.params.push(param);
        let mark = match self.dialect {
            Dialect::Postgres => '$',
            Dialect::Sqlite => '?',
        };
        self.sql.push_str(&format!("{mark}{}", self.params.len()));
    }

    fn compare(&mut self, def: &TableDef, column: &str, operator: &str, value: &Value) {
        self.sql.push_str(&format!("{column} {operator} "));
        // The value a partial index is declared for is written out: a prepared statement whose
        // plan is shared by all values may use the index only then.
        let declared = def.indexes.iter().any(|i| match (&i.partial, value) {
            (Some(Partial::Equals(c, v)), Value::Int(value)) => *c == column && v == value,
            (Some(Partial::EqualsText(c, v)), Value::Text(value)) => {
                operator == "=" && *c == column && v == value
            }
            (Some(Partial::DiffersText(c, v)), Value::Text(value)) => {
                operator == "<>" && *c == column && v == value
            }
            _ => false,
        });
        match value {
            Value::Int(v) if declared => self.sql.push_str(&v.to_string()),
            Value::Text(v) if declared => self.sql.push_str(&format!("'{v}'")),
            value => self.bind(Param::One(value.clone())),
        }
    }

    fn filter(&mut self, def: &TableDef, filter: &[Cond]) {
        for (i, cond) in filter.iter().enumerate() {
            self.sql.push_str(if i == 0 { " WHERE " } else { " AND " });
            self.cond(def, cond);
        }
    }

    fn cond(&mut self, def: &TableDef, cond: &Cond) {
        match cond {
            Cond::Eq(c, v) => self.compare(def, c, "=", v),
            Cond::Ne(c, v) => self.compare(def, c, "<>", v),
            Cond::Lt(c, v) => self.compare(def, c, "<", v),
            Cond::Le(c, v) => self.compare(def, c, "<=", v),
            Cond::Gt(c, v) => self.compare(def, c, ">", v),
            Cond::Ge(c, v) => self.compare(def, c, ">=", v),
            Cond::In(c, vs) => {
                let list = Param::List(vs.clone());
                match self.dialect {
                    Dialect::Postgres => {
                        self.sql.push_str(&format!("{c} = ANY("));
                        self.bind(list);
                        self.sql.push(')');
                    }
                    Dialect::Sqlite => {
                        self.sql
                            .push_str(&format!("{c} IN (SELECT value FROM json_each("));
                        self.bind(list);
                        self.sql.push_str("))");
                    }
                }
            }
            Cond::Within(c, of) => {
                let inner = of.table.def();
                self.sql
                    .push_str(&format!("{c} IN (SELECT {} FROM {}", of.column, inner.name));
                self.filter(inner, &of.filter);
                self.sql.push(')');
            }
            Cond::IsNull(c) => self.sql.push_str(&format!("{c} IS NULL")),
            Cond::NotNull(c) => self.sql.push_str(&format!("{c} IS NOT NULL")),
            Cond::After(columns, values) | Cond::Before(columns, values) => {
                let side = if matches!(cond, Cond::After(..)) {
                    ">"
                } else {
                    "<"
                };
                self.sql
                    .push_str(&format!("({}) {side} (", columns.join(", ")));
                for (i, value) in values.iter().enumerate() {
                    self.sql.push_str(if i == 0 { "" } else { ", " });
                    self.bind(Param::One(value.clone()));
                }
                self.sql.push(')');
            }
        }
    }

    /// The rest of a select after its columns.
    fn rest(&mut self, select: &Select, access: Access) {
        let def = select.table.def();
        self.sql.push_str(&format!(" FROM {}", def.name));
        self.filter(def, &select.filter);
        for (i, (column, order)) in select.order.iter().enumerate() {
            let order = match order {
                Order::Asc => "ASC",
                Order::Desc => "DESC",
            };
            let lead = if i == 0 { " ORDER BY " } else { ", " };
            self.sql.push_str(&format!("{lead}{column} {order}"));
        }
        if let Some(limit) = select.limit {
            self.sql.push_str(" LIMIT ");
            self.bind(Param::One(Value::Int(limit.max(0))));
        }
        if self.dialect == Dialect::Postgres && access == Access::Write {
            self.sql.push_str(match select.lock {
                Lock::None => "",
                Lock::Share => " FOR SHARE",
                Lock::Update => " FOR NO KEY UPDATE",
                Lock::UpdateSkipLocked => " FOR UPDATE SKIP LOCKED",
            });
        }
    }

    fn set(&mut self, sets: &[(&'static str, Value)]) {
        for (i, (column, value)) in sets.iter().enumerate() {
            self.sql.push_str(if i == 0 { " SET " } else { ", " });
            self.sql.push_str(&format!("{column} = "));
            self.bind(Param::One(value.clone()));
        }
    }
}

fn by_key(def: &TableDef, key: &[Value]) -> Vec<Cond> {
    def.key
        .iter()
        .zip(key.iter())
        .map(|(c, v)| Cond::Eq(c, v.clone()))
        .collect()
}

fn scalar(rows: Vec<Vec<Value>>) -> Option<i64> {
    match rows.into_iter().next()?.into_iter().next()? {
        Value::Int(v) => Some(v),
        _ => None,
    }
}

impl<E: Engine> Tx for E {
    fn access(&self) -> Access {
        Engine::access(self)
    }

    fn now_ms(&mut self) -> Result<i64> {
        Engine::now_ms(self)
    }

    fn stamp(&mut self) -> Result<i64> {
        Engine::stamp(self)
    }

    fn horizon(&mut self) -> Result<Horizon> {
        Engine::horizon(self)
    }

    fn new_epoch(&mut self) -> Result<String> {
        Engine::new_epoch(self)
    }

    fn each(&mut self, table: Table, visit: &mut dyn FnMut(&Row) -> Result<()>) -> Result<()> {
        let def = table.def();
        let whole = def.key.iter().fold(Select::from(table), |s, c| s.asc(c));
        let mut text = Text::new(self.dialect(), format!("SELECT {}", columns(def)));
        text.rest(&whole, Engine::access(self));
        self.stream(table, &text.sql, &types(def), &mut |values| {
            visit(&Row::new(table, values)?)
        })
    }

    fn load(&mut self, table: Table, rows: &[Row]) -> Result<()> {
        self.load_rows(table, rows)
    }

    fn statements(&self) -> u64 {
        Engine::statements(self)
    }

    fn get(&mut self, table: Table, key: &[Value], lock: Lock) -> Result<Option<Row>> {
        let mut select = Select::from(table).lock(lock);
        select.filter = by_key(table.def(), key);
        Ok(self.select(&select)?.into_iter().next())
    }

    fn select(&mut self, select: &Select) -> Result<Vec<Row>> {
        let def = select.table.def();
        let mut text = Text::new(self.dialect(), format!("SELECT {}", columns(def)));
        text.rest(select, Engine::access(self));
        self.rows(&text.sql, &text.params, &types(def))?
            .into_iter()
            .map(|values| Row::new(select.table, values))
            .collect()
    }

    fn pluck(&mut self, select: &Select, column: &'static str) -> Result<Vec<Value>> {
        let mut text = Text::new(self.dialect(), format!("SELECT {column}"));
        text.rest(select, Engine::access(self));
        let rows = self.rows(
            &text.sql,
            &text.params,
            &[super::column_type(select.table, column)],
        )?;
        Ok(rows.into_iter().flatten().collect())
    }

    fn distinct(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<Value>> {
        let def = table.def();
        let mut text = Text::new(
            self.dialect(),
            format!("SELECT DISTINCT {column} FROM {}", def.name),
        );
        text.filter(def, filter);
        let rows = self.rows(
            &text.sql,
            &text.params,
            &[super::column_type(table, column)],
        )?;
        Ok(rows.into_iter().flatten().collect())
    }

    fn distinct_by_steps(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<Value>> {
        let def = table.def();
        let mut text = Text::new(self.dialect(), "WITH RECURSIVE step(v) AS (SELECT (");
        text.sql
            .push_str(&format!("SELECT {column} FROM {}", def.name));
        text.filter(def, filter);
        text.sql.push_str(&format!(
            " ORDER BY {column} LIMIT 1) UNION ALL SELECT (SELECT {column} FROM {}",
            def.name
        ));
        text.filter(def, filter);
        let and = if filter.is_empty() { "WHERE" } else { "AND" };
        text.sql.push_str(&format!(
            " {and} {column} > step.v ORDER BY {column} LIMIT 1) FROM step \
             WHERE step.v IS NOT NULL) SELECT v FROM step WHERE v IS NOT NULL"
        ));
        let rows = self.rows(
            &text.sql,
            &text.params,
            &[super::column_type(table, column)],
        )?;
        Ok(rows.into_iter().flatten().collect())
    }

    fn held_without(
        &mut self,
        table: Table,
        column: &'static str,
        values: &[Value],
        but: &[Vec<Cond>],
    ) -> Result<Vec<Value>> {
        if values.is_empty() {
            return Ok(Vec::new());
        }
        let def = table.def();
        let (dialect, list) = (self.dialect(), Param::List(values.to_vec()));
        let mut text = match dialect {
            Dialect::Postgres => {
                let mut text = Text::new(dialect, "SELECT named.value FROM unnest(".to_owned());
                text.bind(list);
                text.sql.push_str("::text[]) AS named (value)");
                text
            }
            Dialect::Sqlite => {
                let mut text = Text::new(dialect, "SELECT named.value FROM json_each(".to_owned());
                text.bind(list);
                text.sql.push_str(") AS named");
                text
            }
        };
        let named = match dialect {
            Dialect::Postgres => "named.value COLLATE \"C\"",
            Dialect::Sqlite => "named.value",
        };
        let row = format!(
            "EXISTS (SELECT 1 FROM {} WHERE {column} = {named}",
            def.name
        );
        text.sql.push_str(&format!(" WHERE {row})"));
        for filter in but {
            text.sql.push_str(&format!(" AND NOT {row}"));
            for cond in filter {
                text.sql.push_str(" AND ");
                text.cond(def, cond);
            }
            text.sql.push(')');
        }
        let rows = self.rows(&text.sql, &text.params, &[ColumnType::Text])?;
        Ok(rows.into_iter().flatten().collect())
    }

    fn count(&mut self, table: Table, filter: &[Cond]) -> Result<i64> {
        let def = table.def();
        let mut text = Text::new(self.dialect(), format!("SELECT count(*) FROM {}", def.name));
        text.filter(def, filter);
        let rows = self.rows(&text.sql, &text.params, &[ColumnType::Int])?;
        Ok(scalar(rows).unwrap_or(0))
    }

    fn count_by(
        &mut self,
        table: Table,
        column: &'static str,
        filter: &[Cond],
    ) -> Result<Vec<(Value, i64)>> {
        let def = table.def();
        let mut text = Text::new(
            self.dialect(),
            format!("SELECT {column}, count(*) FROM {}", def.name),
        );
        text.filter(def, filter);
        text.sql
            .push_str(&format!(" GROUP BY {column} ORDER BY {column}"));
        let types = [super::column_type(table, column), ColumnType::Int];
        let rows = self.rows(&text.sql, &text.params, &types)?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let mut row = row.into_iter();
            if let (Some(key), Some(Value::Int(n))) = (row.next(), row.next()) {
                out.push((key, n));
            }
        }
        Ok(out)
    }

    fn max(&mut self, table: Table, column: &'static str, filter: &[Cond]) -> Result<Option<i64>> {
        let def = table.def();
        let mut text = Text::new(
            self.dialect(),
            format!("SELECT max({column}) FROM {}", def.name),
        );
        text.filter(def, filter);
        let rows = self.rows(&text.sql, &text.params, &[ColumnType::Int])?;
        Ok(scalar(rows))
    }

    fn insert(&mut self, row: &Row) -> Result<()> {
        let def = row.table().def();
        let mut text = Text::new(
            self.dialect(),
            format!("INSERT INTO {} ({}) VALUES (", def.name, columns(def)),
        );
        for (i, value) in row.values().iter().enumerate() {
            if i > 0 {
                text.sql.push_str(", ");
            }
            text.bind(Param::One(value.clone()));
        }
        text.sql.push(')');
        self.execute(&text.sql, &text.params).map(drop)
    }

    fn insert_new(&mut self, row: &Row) -> Result<bool> {
        Ok(self.insert_all(row.table(), std::slice::from_ref(row))? > 0)
    }

    fn insert_all(&mut self, table: Table, rows: &[Row]) -> Result<u64> {
        if rows.is_empty() {
            return Ok(0);
        }
        self.insert_rows(table, rows, Taken::Leave)
    }

    fn replace_all(&mut self, table: Table, rows: &[Row]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        self.insert_rows(table, rows, Taken::Replace).map(drop)
    }

    fn update(&mut self, row: &Row) -> Result<bool> {
        let def = row.table().def();
        let sets: Vec<(&'static str, Value)> = def
            .columns
            .iter()
            .zip(row.values())
            .filter(|(c, _)| !def.key.contains(&c.name))
            .map(|(c, v)| (c.name, v.clone()))
            .collect();
        Ok(self.update_where(row.table(), &by_key(def, &row.key()), &sets)? > 0)
    }

    fn update_where(
        &mut self,
        table: Table,
        filter: &[Cond],
        sets: &[(&'static str, Value)],
    ) -> Result<u64> {
        let def = table.def();
        let mut text = Text::new(self.dialect(), format!("UPDATE {}", def.name));
        text.set(sets);
        text.filter(def, filter);
        self.execute(&text.sql, &text.params)
    }

    fn raise(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Value, i64)],
    ) -> Result<u64> {
        if to.is_empty() {
            return Ok(0);
        }
        self.raise_rows(table, key, column, to)
    }

    fn delete(&mut self, table: Table, key: &[Value]) -> Result<bool> {
        Ok(self.delete_where(table, &by_key(table.def(), key))? > 0)
    }

    fn delete_where(&mut self, table: Table, filter: &[Cond]) -> Result<u64> {
        let def = table.def();
        let mut text = Text::new(self.dialect(), format!("DELETE FROM {}", def.name));
        text.filter(def, filter);
        self.execute(&text.sql, &text.params)
    }

    fn add(
        &mut self,
        table: Table,
        key: &[Value],
        column: &'static str,
        delta: i64,
    ) -> Result<Option<i64>> {
        let def = table.def();
        let mut text = Text::new(
            self.dialect(),
            format!("UPDATE {} SET {column} = {column} + ", def.name),
        );
        text.bind(Param::One(Value::Int(delta)));
        text.filter(def, &by_key(def, key));
        text.sql.push_str(&format!(" RETURNING {column}"));
        let rows = self.rows(&text.sql, &text.params, &[ColumnType::Int])?;
        Ok(scalar(rows))
    }

    fn add_where(
        &mut self,
        table: Table,
        filter: &[Cond],
        column: &'static str,
        delta: i64,
    ) -> Result<u64> {
        let def = table.def();
        let mut text = Text::new(
            self.dialect(),
            format!("UPDATE {} SET {column} = {column} + ", def.name),
        );
        text.bind(Param::One(Value::Int(delta)));
        text.filter(def, filter);
        self.execute(&text.sql, &text.params)
    }
}
