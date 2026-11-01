import type { ComponentType } from "react";

import ListPage from "./pages/ListPage";
import { useRoute } from "./router";
import "./App.css";

const routes: Record<string, ComponentType> = {
  "/": ListPage,
};

function App() {
  const route = useRoute();
  const Page = routes[route];

  if (!Page) {
    return (
      <main className="container">
        <h1>Page not found</h1>
        <p>
          <a href="#/">Back to apps</a>
        </p>
      </main>
    );
  }

  return <Page />;
}

export default App;
